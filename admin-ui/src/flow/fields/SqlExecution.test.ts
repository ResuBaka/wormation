import { create } from '@bufbuild/protobuf'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { computed, shallowRef } from 'vue'
import { afterEach, expect, it, vi } from 'vitest'
import { runClient } from '@/api/client'
import { FlowSettingsSchema, NodeSettingsSchema } from '@/gen/wormation/v1/flow_pb'
import { CancelRunResponseSchema, StartRunResponseSchema, WatchRunResponseSchema } from '@/gen/wormation/v1/run_pb'
import SqlExecution from './SqlExecution.vue'
import { sqlRunBlocker, sqlRunContext, sqlRunRequest, type SqlRunContext } from './sqlRun'

vi.mock('@/api/client', () => ({
  runClient: { startRun: vi.fn(), watchRun: vi.fn(), cancelRun: vi.fn() },
  errorMessage: (error: Error) => error.message,
}))
enableAutoUnmount(afterEach)
afterEach(() => vi.resetAllMocks())

function fixture(): SqlRunContext {
  return {
    flowId: 'flow', flowName: 'Orders', nodeId: 'sqlTestInput', triggerVersion: 1,
    packageMember: false, busy: false,
    settings: create(FlowSettingsSchema, { environment: 'qa', timeoutMs: 2000, errorFlowId: 'notify' }),
    data: {
      type: 'integration.postgres', behaviorVersion: 2, disabled: false,
      settings: create(NodeSettingsSchema, { retry: { maxAttempts: 5 }, timeoutMs: 1000 }),
      config: { sql: 'SELECT 1', operation: 'execute', credential: 'db', parameters: ['{{ $json.id }}'] },
    },
  }
}

it('executes only the draft with its original bindings, environment and version, without retrying writes', () => {
  const context = fixture()
  const sql = 'UPDATE orders SET paid=true WHERE id=$1'
  const request = sqlRunRequest(context, sql, '{"id":42}')
  expect(request.inputJson).toBe('{"id":42}')
  expect(request.draft.nodes).toHaveLength(2)
  expect(request.triggerNodeId).not.toBe(context.nodeId)
  expect(request.draft.edges).toMatchObject([{ from: request.triggerNodeId, to: context.nodeId }])
  const target = request.draft.nodes[1]
  expect(JSON.parse(target.configJson)).toEqual({ ...context.data.config, sql })
  expect(target.behaviorVersion).toBe(2)
  expect(target.settings?.retry).toBeUndefined()
  expect(target.settings?.timeoutMs).toBe(1000)
  expect(request.draft.settings).toMatchObject({ environment: 'qa', timeoutMs: 2000, errorFlowId: '' })
  expect(context.data.config.sql).toBe('SELECT 1')
})

it('requires an enabled, unpinned standalone SQL node with a credential and one input object', () => {
  const context = fixture()
  const blocked = () => sqlRunBlocker(context, 'SELECT 1', '{}')
  expect(blocked()).toBe('')
  expect(sqlRunBlocker(context, '  ', '{}')).toBeTruthy()
  for (const input of ['[]', 'null', '42', '{']) expect(sqlRunBlocker(context, 'SELECT 1', input)).toBeTruthy()
  for (const patch of [{ disabled: true }, { pinData: '{"main":[{}]}' }, { config: {} }, { type: 'core.code' }]) {
    context.data = { ...fixture().data, ...patch }
    expect(blocked()).toBeTruthy()
  }
  context.data = fixture().data
  context.packageMember = true
  expect(blocked()).toBeTruthy()
})

it('ignores a late start after switching flows and never submits a pending statement twice', async () => {
  const context = shallowRef(fixture())
  let resolveStart: (() => void) | undefined
  vi.mocked(runClient.startRun).mockReturnValueOnce(new Promise(resolve => {
    resolveStart = () => resolve(create(StartRunResponseSchema, { runId: 'old' }))
  }))
  const wrapper = mount(SqlExecution, {
    props: { nodeId: context.value.nodeId, sql: 'SELECT 1' },
    global: { provide: { [sqlRunContext]: context } },
  })
  const button = wrapper.get('button')
  await Promise.all([button.trigger('click'), button.trigger('click')])
  expect(runClient.startRun).toHaveBeenCalledTimes(1)
  context.value = { ...fixture(), flowId: 'other' }
  expect(resolveStart).toBeDefined()
  resolveStart?.()
  await flushPromises()
  expect(runClient.watchRun).not.toHaveBeenCalled()
  expect(wrapper.text()).not.toContain('Results')
  expect(wrapper.get('button').text()).toBe('Execute')
})

it('keeps failures local, supports retry and requests cancellation of only the SQL run', async () => {
  const context = fixture()
  const start = vi.mocked(runClient.startRun)
  start.mockRejectedValueOnce(new Error('Invalid parameter'))
    .mockResolvedValue(create(StartRunResponseSchema, { runId: 'test' }))
  let finish = () => {}
  const done = new Promise<void>(resolve => { finish = resolve })
  vi.mocked(runClient.watchRun).mockImplementation(async function* () {
    yield create(WatchRunResponseSchema, { state: { run: { id: 'test', status: 'running' } } })
    await done
    yield create(WatchRunResponseSchema, { state: { run: { id: 'test', status: 'cancelled' } } })
  })
  vi.mocked(runClient.cancelRun).mockResolvedValue(create(CancelRunResponseSchema))
  const wrapper = mount(SqlExecution, {
    props: { nodeId: context.nodeId, sql: 'SELECT 1' },
    global: { provide: { [sqlRunContext]: computed(() => context) } },
  })
  expect(start).not.toHaveBeenCalled()
  await wrapper.get('button').trigger('click')
  await flushPromises()
  expect(wrapper.get('[role=alert]').text()).toContain('Invalid parameter')
  await wrapper.get('button').trigger('click')
  await flushPromises()
  expect(wrapper.get('button').text()).toBe('Stop')
  expect(wrapper.find('[role=alert]').exists()).toBe(false)
  await wrapper.get('button').trigger('click')
  expect(runClient.cancelRun).toHaveBeenCalledWith({ runId: 'test' })
  finish()
  await flushPromises()
  expect(wrapper.text()).toContain('cancelled')
  expect(start).toHaveBeenCalledTimes(2)
})
