import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { versionClient } from '@/api/client'
import { GetWorkflowVariableResponseSchema, ListWorkflowVariablesResponseSchema } from '@/gen/wormation/v1/version_pb'
import WorkflowVariables from './WorkflowVariables.vue'

vi.mock('@/api/client', () => ({ versionClient: { listWorkflowVariables: vi.fn(), getWorkflowVariable: vi.fn() }, errorMessage: String }))
vi.mock('@/stores/auth', () => ({ useAuthStore: () => ({ editor: false, administrator: false }) }))

it('lists only metadata for a viewer and fetches one value on demand without write actions', async () => {
  vi.mocked(versionClient.listWorkflowVariables).mockResolvedValue(create(ListWorkflowVariablesResponseSchema, { entries: [{ name: 'cursor', kind: 'string' }] }))
  vi.mocked(versionClient.getWorkflowVariable).mockResolvedValue(create(GetWorkflowVariableResponseSchema, { found: true, valueJson: '"00123"', revision: 'original' }))
  const wrapper = mount(WorkflowVariables, { attachTo: document.body, props: { flowId: 'flow' } })
  try {
    await wrapper.get('button').trigger('click')
    await flushPromises()
    expect(document.body.textContent).toContain('Read-only access')
    expect(versionClient.getWorkflowVariable).not.toHaveBeenCalled()
    document.querySelector('strong')?.closest('button')?.click()
    await flushPromises()
    expect(document.querySelector('textarea')?.value).toBe('00123')
    expect(document.querySelector('fieldset')?.disabled).toBe(true)
    expect(document.body.textContent).not.toMatch(/Save This flow|Delete This flow/)
  } finally { wrapper.unmount() }
})
