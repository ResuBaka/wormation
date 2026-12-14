import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { pluginClient } from '@/api/client'
import { ListPluginSourcesResponseSchema, SearchPluginsResponseSchema } from '@/gen/wormation/v1/plugin_pb'
import PluginMarketplace from './PluginMarketplace.vue'

vi.mock('@/api/client', () => ({
  credentialClient: {},
  pluginClient: { listPluginSources: vi.fn(), searchPlugins: vi.fn(), fetchPlugin: vi.fn() },
  errorMessage: (error: Error) => error.message,
}))

it('keeps private registrations out of public search and fetches no bundles on search', async () => {
  vi.mocked(pluginClient.listPluginSources).mockResolvedValue(create(ListPluginSourcesResponseSchema, {
    discoveryEnabled: true,
    sources: [{ name: 'Private fixture', repository: 'https://private.example/repo' }],
  }))
  vi.mocked(pluginClient.searchPlugins).mockResolvedValue(create(SearchPluginsResponseSchema, {
    partial: true,
    repositories: [{ id: 3n, name: 'example/public', installed: true }],
  }))
  const view = mount(PluginMarketplace, {
    props: { installed: [], modelValue: 'Private sources' },
    global: { stubs: { SegmentedControl: true } },
  })
  await flushPromises()
  expect(view.text()).toContain('Private fixture')
  expect(pluginClient.searchPlugins).not.toHaveBeenCalled()
  await view.setProps({ modelValue: 'Marketplace' })
  await view.get('input').setValue('format')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(pluginClient.searchPlugins).toHaveBeenCalledWith({ query: 'format', page: 0 }, expect.anything())
  expect(view.text()).not.toContain('private.example')
  expect(view.text()).toContain('partial results')
  expect(view.get('a').attributes('href')).toBe('https://github.com/example/public')
  expect(pluginClient.fetchPlugin).not.toHaveBeenCalled()
  view.unmount()
})
