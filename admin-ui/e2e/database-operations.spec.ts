import { createClient } from '@connectrpc/connect'
import { createGrpcWebTransport } from '@connectrpc/connect-web'
import { expect, test } from '@playwright/test'
import { AuthService } from '../src/gen/wormation/v1/auth_pb'
import { CredentialService } from '../src/gen/wormation/v1/credential_pb'
import { FlowService } from '../src/gen/wormation/v1/flow_pb'
import { DataSide, RunService } from '../src/gen/wormation/v1/run_pb'

for (const kind of ['postgres', 'mysql', 'mariadb']) {
  const port = process.env[`E2E_${kind.toUpperCase()}_PORT`]
  test(`persist both Record Exists branches on ${kind}`, async ({ baseURL }) => {
    test.skip(!port || process.env.E2E_VERSIONED !== '1', 'Needs disposable orders.sample_rows and E2E_VERSIONED=1')
    if (!baseURL || !port) throw new Error('Missing fixture URL')
    const transport = createGrpcWebTransport({ baseUrl: baseURL })
    const { token } = await createClient(AuthService, transport).login({ email: 'smoke@example.test', password: 'browser-smoke-password' })
    const caller = { headers: { Authorization: `Bearer ${token}`, 'x-wormation-node-versions': '1' } }
    const flows = createClient(FlowService, transport)
    const runs = createClient(RunService, transport)
    const { credential } = await createClient(CredentialService, transport).createCredential({
      name: `${kind} routing`, type: kind === 'postgres' ? 'postgres' : 'mysql',
      fields: { host: '127.0.0.1', port, database: 'orders', username: 'fixture', password: 'fixture', tls: 'disable' },
    }, caller)
    const db = { type: `integration.${kind}`, behaviorVersion: 2 }
    const config = { credential: credential?.id, namespace: kind === 'postgres' ? 'public' : 'orders', relation: 'sample_rows' }
    const { flow } = await flows.saveFlow({ flow: {
      name: `Route ${kind}`, nodes: [
        { id: 'start', type: 'trigger.start', configJson: '{}' },
        { id: 'rows', ...db, configJson: JSON.stringify({ ...config, operation: 'query', sqlVersion: 1, sql: "SELECT 7 AS id, 'A' AS tag UNION ALL SELECT 9, 'B' UNION ALL SELECT 7, 'C' ORDER BY tag" }) },
        { id: 'probe', ...db, configJson: JSON.stringify({ ...config, operation: 'exists', filters: [{ column: 'label', operator: 'eq', value: '{{ $json.id }}' }] }) },
        ...['yes', 'no'].map(id => ({ id, type: 'core.noop', configJson: '{}' })),
      ], edges: [{ from: 'start', to: 'rows' }, { from: 'rows', to: 'probe' }, { from: 'probe', fromPort: 'true', to: 'yes' }, { from: 'probe', fromPort: 'false', to: 'no' }],
    } }, caller)
    if (!flow) throw new Error('Missing flow')
    const { runId } = await runs.startRun({ flowId: flow.id, draft: flow, inputJson: '{}' }, caller)
    const state = async () => (await runs.getRun({ runId }, caller)).state
    await expect.poll(async () => (await state())?.run?.status).toBe('succeeded')
    expect((await state())?.nodes.find(n => n.nodeId === 'probe')?.itemCounts).toEqual({ true: 2n, false: 1n })
    const output = async (nodeId: string) => JSON.parse((await runs.getNodeData({ runId, nodeId, side: DataSide.OUTPUT }, caller)).itemsJson)
    expect(await output('yes')).toEqual([{ id: 7, tag: 'A' }, { id: 7, tag: 'C' }])
    expect(await output('no')).toEqual([{ id: 9, tag: 'B' }])
  })
}
