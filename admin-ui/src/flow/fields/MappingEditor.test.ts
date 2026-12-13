import { create } from '@bufbuild/protobuf'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, test, vi } from 'vitest'
import { computed } from 'vue'
import { flowClient } from '@/api/client'
import { PreviewMappingResponseSchema, SuggestMappingResponseSchema } from '@/gen/wormation/v1/flow_pb'
import { editorAssistant } from '../assistant'
import { expressionInputPage } from '../dataMapping'
import MappingEditor from './MappingEditor.vue'
import { aiCandidates, discover, key, mappingContext, matchFields } from './mapping'

vi.mock('@/api/client', () => ({ flowClient: { previewMapping: vi.fn(), suggestMapping: vi.fn() }, errorMessage: String }))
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

function editor() {
  const wrapper = mount(MappingEditor, {
    props: { nodeId: 'map', runId: 'r', config: { version: 1, rules: [], targets } },
    global: {
      provide: {
        [expressionInputPage]: computed(() => ({ nodeId: 'map', runId: 'r', items: [{ email: 'private', customer_id: '007', surname: 'L.' }] })),
        [mappingContext]: computed(() => ({ flowId: 'flow', tables: [] })),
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
  await wrapper.get('textarea[placeholder="Example target object"]').setValue('{"address":""}')
  const target = wrapper.get('textarea[placeholder="Example target object"]').element.closest('details')
  target?.querySelectorAll('button').forEach(button => {
    if (button.textContent?.trim() === 'Read JSON') button.click()
  })
  await flushPromises()
  expect(wrapper.text()).toContain('− email')
  expect(wrapper.text()).not.toContain('Broken connection')
  await click('Use schema')
  expect(wrapper.text()).toContain('Broken connection')
  await click('Apply mapping')
  expect(wrapper.emitted('apply')).toBeUndefined()
})
