import { buildClientSchema, validateSchema, type IntrospectionQuery } from 'graphql'
import { credentialClient, runClient } from '@/api/client'
import { DataSide } from '@/gen/wormation/v1/run_pb'
import { isActive, nodeStates } from '../runview'
import type { Config } from '../schema'

// buildClientSchema checks the type references, fields and directives on construction.
function introspection(value: unknown): value is IntrospectionQuery {
  return !!value && typeof value === 'object' && '__schema' in value && !!value.__schema &&
    typeof value.__schema === 'object' && 'types' in value.__schema && Array.isArray(value.__schema.types)
}

export async function fetchSchema(endpoint: string, credentialId: string | undefined, signal: AbortSignal) {
  const { jobId } = await credentialClient.beginGraphqlSchema({ endpoint, credentialId }, { signal })
  while (!signal.aborted) {
    await new Promise(resolve => setTimeout(resolve, 500))
    const page = await credentialClient.getGraphqlSchema({ jobId }, { signal })
    if (page.error) throw new Error(page.error)
    if (!page.schemaJson) continue
    const value: unknown = JSON.parse(page.schemaJson)
    if (!introspection(value)) throw new Error('Invalid introspection response')
    const schema = buildClientSchema(value)
    const [error] = validateSchema(schema)
    if (error) throw error
    return schema
  }
  throw new Error('Schema request cancelled')
}

export async function execute(flowId: string, config: Config, signal: AbortSignal) {
  const nodeId = 'graphql'
  const start = performance.now()
  const { runId } = await runClient.startRun({
    flowId, inputJson: '{}', triggerNodeId: 'start', targetNodeId: nodeId,
    draft: {
      id: flowId, name: 'GraphQL playground',
      nodes: [
        { id: 'start', type: 'trigger.start', configJson: '{}' },
        { id: nodeId, type: 'integration.graphql', configJson: JSON.stringify(config) },
      ],
      edges: [{ from: 'start', to: nodeId, fromPort: 'main', toPort: 'main' }],
    },
  }, { signal })
  for await (const { state } of runClient.watchRun({ runId }, { signal })) {
    if (!state?.run || isActive(state)) continue
    const node = nodeStates(state).get(nodeId)
    if (state.run.status !== 'succeeded') throw new Error(node?.error || state.run.error || state.run.status)
    const page = await runClient.getNodeData({ runId, nodeId, side: DataSide.OUTPUT, limit: 1 }, { signal })
    const items: unknown = JSON.parse(page.itemsJson || '[]')
    const item: unknown = Array.isArray(items) ? items[0] : undefined
    if (!item || typeof item !== 'object' || !('body' in item) || !('status' in item))
      throw new Error(page.error || 'No response retained for this run.')
    return { status: `HTTP ${item.status} · ${Math.round(performance.now() - start)} ms`, text: JSON.stringify(item.body, null, 2) }
  }
  throw new Error('Run stream closed. Check Executions before sending another request.')
}
