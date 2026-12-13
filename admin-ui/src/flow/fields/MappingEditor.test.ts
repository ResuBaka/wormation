import { create } from '@bufbuild/protobuf'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, test, vi } from 'vitest'
import { computed } from 'vue'
import { flowClient } from '@/api/client'
import { PreviewMappingResponseSchema, SuggestMappingResponseSchema } from '@/gen/wormation/v1/flow_pb'
import { editorAssistant } from '../assistant'
import { expressionInputPage } from '../dataMapping'
import MappingEditor from './MappingEditor.vue'
import { aiCandidates, discover, key, mappingContext, matchFields, type Table } from './mapping'

vi.mock('@/api/client', () => ({
  flowClient: { previewMapping: vi.fn(), suggestMapping: vi.fn() },
  credentialClient: {
    beginDatabaseCatalog: async () => ({ jobId: 'columns' }),
    getDatabaseCatalog: async () => ({ status: 'succeeded', names: ['customer_id', 'address'], columns: [] }),
  },
  errorMessage: String,
}))
enableAutoUnmount(afterEach)
const sources = discover([{ email: 'private', customer_id: '007', surname: 'L.' }])
const targets = discover([{ email: '', customerId: '', familyName: '' }])

test('exact paths win, normalized matches are reviewable and ambiguous or generated fields are not proposed', () => {
  const source = discover([{ user_id: 1, 'user-id': 2, 'a.b': 'hello', a: { b: 'world' }, id: 5 }])
  const target = [...discover([{ userId: 1, user_id: 1, 'a.b': '', a: { b: 2 } }]), { path: ['id'], type: 'number', generated: true }]
  const { candidates, issues } = matchFields(source, target, [])
  expect(issues.get(key(['userId']))).toBe('Ambiguous')
  expect(issues.get(key(['a', 'b']))).toBe('Check types')
  expect(candidates.filter(c => c.selected).map(c => c.rule.from)).toEqual([['user_id'], ['a.b']])
  expect(matchFields(source, target, candidates.map(c => c.rule)).candidates).toEqual([])
  expect(() => aiCandidates([{ target: 12, source: 0, transform: 'copy', reason: '' }], sources, targets)).toThrow()
})

function editor(tables: Table[] = [], unconfiguredOutputs: string[] = []) {
  const wrapper = mount(MappingEditor, {
    attachTo: document.body,
    props: { nodeId: 'map', runId: 'r', config: { version: 1, rules: [], targets } },
    global: {
      provide: {
        [expressionInputPage]: computed(() => ({ nodeId: 'map', runId: 'r', items: [{ email: 'private', customer_id: '007', surname: 'L.' }] })),
        [mappingContext]: computed(() => ({ flowId: 'flow', tables, unconfiguredOutputs })),
        [editorAssistant]: computed(() => () => {}),
      },
      renderStubDefaultSlot: true,
      stubs: { Dialog: true, DialogContent: true, DialogTitle: true, DialogDescription: true },
    },
  })
  async function click(text: string) {
    const button = wrapper.findAll('button').find(b => b.text() === text)
    if (!button) throw new Error(`Missing ${text}`)
    await button.trigger('click')
  }
  return { wrapper, click }
}

test('manual connections survive auto-map, undo and save without sample values', async () => {
  const { wrapper, click } = editor()
  await click('Edit field mapping')
  await wrapper.get('[data-end=\'source["surname"]\'] button').trigger('click')
  await wrapper.get('[data-end=\'target["familyName"]\'] button').trigger('click')
  await click('Auto-map')
  await click('Apply selected')
  expect(wrapper.findAll('article')).toHaveLength(3)
  await click('Undo')
  expect(wrapper.findAll('article')).toHaveLength(1)
  vi.mocked(flowClient.previewMapping).mockResolvedValueOnce(create(PreviewMappingResponseSchema, { resultsJson: '[]' }))
  await click('Apply mapping')
  await flushPromises()
  const config = wrapper.emitted('apply')?.[0]?.[0]
  expect(config).toMatchObject({ rules: [{ from: ['surname'], to: ['familyName'] }] })
  expect(JSON.stringify(config)).not.toContain('private')
})

test('AI requires schema confirmation and an edit invalidates late replies', async () => {
  const { wrapper, click } = editor()
  await click('Edit field mapping')
  await click('Suggest with AI')
  expect(flowClient.suggestMapping).not.toHaveBeenCalled()
  let release = () => {}
  vi.mocked(flowClient.suggestMapping).mockReturnValueOnce(new Promise(resolve => {
    release = () => resolve(create(SuggestMappingResponseSchema, { suggestionsJson: '[{"source":0,"target":0,"reason":"stale","transform":"copy"}]' }))
  }))
  await click('Send schema')
  expect(vi.mocked(flowClient.suggestMapping).mock.calls[0]?.[0].fieldsJson).toBe(JSON.stringify({ sources, targets }))
  await wrapper.get('[aria-label="Literal for familyName"]').trigger('click')
  release()
  await flushPromises()
  expect(wrapper.text()).not.toContain('stale')
})

test('schema refresh needs confirmation and exposes broken connections', async () => {
  const { wrapper, click } = editor()
  await click('Edit field mapping')
  await wrapper.get('[data-end=\'source["email"]\'] button').trigger('click')
  await wrapper.get('[data-end=\'target["email"]\'] button').trigger('click')
  await click('Add or load fields')
  await click('From example')
  await wrapper.get('#target-example').setValue('{"address":""}')
  await click('Review replacement')
  expect(wrapper.text()).toContain('− email')
  expect(wrapper.text()).not.toContain('Broken connection')
  await click('Use schema')
  expect(wrapper.text()).toContain('Broken connection')
  await click('Apply mapping')
  expect(wrapper.emitted('apply')).toBeUndefined()
})

test('explains database discovery and supports a typed target without JSON or a connected node', async () => {
  const { wrapper, click } = editor()
  await wrapper.setProps({ config: { version: 1, rules: [] } })
  expect(wrapper.text()).toContain('connect the Map Fields output')
  await click('Edit field mapping')
  expect(wrapper.text()).toContain('PostgreSQL, MySQL or MariaDB')
  expect(wrapper.find('#target-example').exists()).toBe(false)
  await wrapper.get('[data-end=\'source["customer_id"]\'] button').trigger('click')
  await wrapper.get('input[placeholder="e.g. customerId"]').setValue('contactId')
  await wrapper.get('select[aria-label="Target data type"]').setValue('string')
  await click('Add and connect')
  expect(wrapper.get('[aria-label="Conversion"]').element).toHaveProperty('value', 'string')
  vi.mocked(flowClient.previewMapping).mockResolvedValueOnce(create(PreviewMappingResponseSchema, { resultsJson: '[]' }))
  await click('Apply mapping')
  await flushPromises()
  expect(wrapper.emitted('apply')?.[0]?.[0]).toMatchObject({
    targets: [{ path: ['contactId'], type: 'string' }],
    rules: [{ from: ['customer_id'], to: ['contactId'], type: 'string' }],
  })
})

test('shows the operation to fix or the connected table picker', async () => {
  const incomplete = editor([], ['Destination DB'])
  await incomplete.click('Edit field mapping')
  await incomplete.click('Add or load fields')
  expect(incomplete.wrapper.text()).toContain('Set Destination DB to Insert row or Upsert row')
  const ready = editor([{ id: 'out', name: 'Write', config: { relation: 'customers' }, direction: 'target' }])
  await ready.click('Edit field mapping')
  await ready.click('Add or load fields')
  expect(ready.wrapper.get('[aria-label="target table"]').text()).toContain('customers')
  expect(ready.wrapper.text()).not.toContain('connect the Map Fields output')
})

test('using a table schema returns to the first target column with setup collapsed', async () => {
  const { wrapper, click } = editor([{ id: 'out', name: 'Write', direction: 'target',
    config: { credential: 'db', namespace: 'public', relation: 'customers' } }])
  await click('Edit field mapping')
  const pane = wrapper.get('[aria-label="Target fields"]')
  await pane.get('[aria-label="Search target"]').setValue('email')
  await click('Add or load fields')
  pane.element.scrollTop = 200
  await pane.get('[aria-label="target table"]').setValue('out')
  await flushPromises()
  await click('Use schema')
  await flushPromises()
  expect(pane.element.scrollTop).toBe(0)
  expect(pane.get('[data-end]').text()).toContain('customer_id')
  expect(pane.find('[aria-label="target table"]').exists()).toBe(false)
  expect(pane.get('[aria-label="Target data type"]').isVisible()).toBe(false)
  await click('Add or load fields')
  expect(pane.get('[aria-label="target table"]').text()).toContain('customers')
})

test('example JSON shows detected paths and keeps example values out of the mapping', async () => {
  const { wrapper, click } = editor()
  await wrapper.setProps({ config: { version: 1, rules: [] } })
  await click('Edit field mapping')
  await click('From example')
  await wrapper.get('#target-example').setValue('{"contact":')
  expect(wrapper.text()).toContain('Invalid JSON')
  await wrapper.get('#target-example').setValue('{"contact":{"address":"sample@example.test"}}')
  expect(wrapper.text()).toContain('contact.address')
  await click('Use detected fields')
  await wrapper.get('[data-end=\'source["email"]\'] button').trigger('click')
  await wrapper.get('[data-end=\'target["contact","address"]\'] button').trigger('click')
  vi.mocked(flowClient.previewMapping).mockResolvedValueOnce(create(PreviewMappingResponseSchema, { resultsJson: '[]' }))
  await click('Apply mapping')
  await flushPromises()
  const config = wrapper.emitted('apply')?.[0]?.[0]
  expect(config).toMatchObject({ rules: [{ from: ['email'], to: ['contact', 'address'] }] })
  expect(JSON.stringify(config)).not.toContain('sample@example.test')
})
