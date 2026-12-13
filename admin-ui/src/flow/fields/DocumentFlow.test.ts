import { create } from '@bufbuild/protobuf'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, test, vi } from 'vitest'
import { flowClient } from '@/api/client'
import { PreviewDocumentResponseSchema } from '@/gen/wormation/v1/flow_pb'
import DocumentFlow from './DocumentFlow.vue'

vi.mock('@/api/client', () => ({ flowClient: { previewDocument: vi.fn() }, errorMessage: String }))
enableAutoUnmount(afterEach)

function open() {
  const wrapper = mount(DocumentFlow, {
    props: { nodeId: 'parser', config: { format: 'xml', outputFormat: 'tree', text: '{{ $json.body }}' } },
    global: {
      renderStubDefaultSlot: true,
      stubs: { Dialog: true, DialogContent: true, DialogTitle: true, DialogDescription: true, ExpressionModeField: true },
    },
  })
  const click = async (label: string) => {
    const button = wrapper.findAll('button').find(b => b.text() === label)
    if (!button) throw new Error(`Missing ${label}`)
    await button.trigger('click')
  }
  return { wrapper, click }
}

test('pasted sample is temporary and XML tree settings are explicit', async () => {
  const { wrapper, click } = open()
  await wrapper.get('[aria-label="Preview source"]').setValue('-1')
  await wrapper.get('textarea').setValue('<r/>')
  await wrapper.get('[aria-label="Output format"]').setValue('xml')
  await click('Apply settings')
  expect(wrapper.emitted('apply')?.[0]?.[0]).toMatchObject({
    text: '{{ $json.body }}', targetFormat: 'xml', targetXmlShape: 'tree',
  })
})

test('late previews cannot replace edited data and HTML remains inert', async () => {
  const { wrapper, click } = open()
  await wrapper.get('[aria-label="Preview source"]').setValue('-1')
  await wrapper.get('textarea').setValue('<r/>')
  const response = create(PreviewDocumentResponseSchema, {
    dataJson: '{"name":"example"}', outputJson: '{"text":"<img src=x>"}',
  })
  let release = () => {}
  const pending = new Promise<typeof response>(resolve => { release = () => resolve(response) })
  vi.mocked(flowClient.previewDocument).mockReturnValueOnce(pending).mockResolvedValueOnce(response)
  await click('Preview')
  await wrapper.get('textarea').setValue('<other/>')
  release()
  await flushPromises()
  expect(wrapper.text()).not.toContain('example')
  await click('Preview')
  await flushPromises()
  expect(wrapper.text()).toContain('<img src=x>')
  expect(wrapper.find('img').exists()).toBe(false)
})

test('highlights structured preview data and JSON output', async () => {
  const { wrapper, click } = open()
  await wrapper.get('[aria-label="Preview source"]').setValue('-1')
  await wrapper.get('textarea').setValue('<r/>')
  const dataJson = '{"urlset":{"xmlns":"urn:sitemap"}}'
  vi.mocked(flowClient.previewDocument).mockResolvedValueOnce(create(PreviewDocumentResponseSchema, { dataJson }))
  await click('Preview')
  await flushPromises()
  expect(wrapper.findAll('.json-key').map(key => key.text())).toEqual(['"urlset"', '"xmlns"'])

  await wrapper.get('input[type="checkbox"]').setValue(true)
  expect(wrapper.findAll('.json-key').map(key => key.text())).toEqual(['"urlset"', '"xmlns"', '"urlset"', '"xmlns"'])
})
