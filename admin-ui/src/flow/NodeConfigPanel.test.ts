import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, expect, it } from 'vitest'
import NodeConfigPanel from './NodeConfigPanel.vue'

enableAutoUnmount(afterEach)

async function panel() {
  const wrapper = mount(NodeConfigPanel, {
    props: { nodeId: 'original', config: { existing: true } },
    global: { stubs: {
      Dialog: { props: ['open'], template: '<div v-if="open" role="dialog"><slot /></div>' },
      DialogContent: { template: '<div><slot /></div>' }, DialogTitle: true, DialogDescription: true,
    } },
  })
  async function click(text: string) {
    const button = wrapper.findAll('button').find(b => b.text() === text)
    if (!button) throw new Error(`Missing ${text}`)
    await button.trigger('click')
  }
  await click('Edit as JSON')
  return { wrapper, click, inline: wrapper.get('textarea'), area: () => wrapper.get('[role=dialog] textarea') }
}

it.each(['{"pending":42}', '{"unfinished":'])('isolates pending text on blur and cancel: %s', async text => {
  const { wrapper, click, inline, area } = await panel()
  await inline.setValue(text)
  await inline.trigger('blur', { relatedTarget: wrapper.get('[data-expand-json]').element })
  await click('Expand editor')
  await area().setValue('{"discard":true}')
  await click('Cancel')
  expect(inline.element.value).toBe(text)
  await click('Expand editor')
  expect(area().attributes('aria-label')).toContain('Expanded')
  expect(wrapper.get<HTMLTextAreaElement>('[role=dialog] textarea').element.value).toBe(text)
  await area().setValue('[]')
  await click('Apply')
  expect(wrapper.get('[role=dialog] [role=alert]').text()).toContain('JSON object')
  expect(wrapper.emitted('update:config')).toBeUndefined()
  await area().setValue('{"custom":"{{ $json.id }}"}')
  await click('Apply')
  expect(wrapper.emitted('update:config')).toEqual([[{ custom: '{{ $json.id }}' }]])
})

it('does not emit for unchanged or invalidated drafts', async () => {
  const { wrapper, click, area } = await panel()
  await click('Expand editor')
  await click('Apply')
  await click('Expand editor')
  await area().setValue('{"pending":true}')
  await wrapper.setProps({ nodeId: 'new', config: { other: true } })
  expect(wrapper.find('[role=dialog]').exists()).toBe(false)
  await click('Expand editor')
  await wrapper.setProps({ readonly: true })
  expect(wrapper.find('[role=dialog]').exists()).toBe(false)
  expect(wrapper.find('[data-expand-json]').exists()).toBe(false)
  expect(wrapper.emitted('update:config')).toBeUndefined()
})
