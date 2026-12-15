import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { expect, it, vi } from 'vitest'
import { flowClient, pluginClient } from '@/api/client'
import { ListNodeTypesResponseSchema } from '@/gen/wormation/v1/flow_pb'
import { ListPluginsResponseSchema, PluginVersionSchema } from '@/gen/wormation/v1/plugin_pb'
import PluginsView from './PluginsView.vue'

vi.mock('@/api/client', () => ({
  flowClient: { listNodeTypes: vi.fn() },
  pluginClient: { listPlugins: vi.fn(), setPluginActivation: vi.fn() },
}))
vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => vi.fn() }))

it('offers activation for the installed version without automatically granting permissions', async () => {
  const plugin = create(PluginVersionSchema, {
    package: 'demo', version: '2.0.0', requestedHosts: ['example.org'], requestsCredential: true,
  })
  vi.mocked(pluginClient.listPlugins).mockResolvedValue(create(ListPluginsResponseSchema, { plugins: [plugin] }))
  const view = mount(PluginsView, {
    attachTo: document.body,
    global: { plugins: [createPinia()], stubs: { PluginMarketplace: true } },
  })
  try {
    await flushPromises()
    const marketplace = view.getComponent({ name: 'PluginMarketplace' })
    const click = (name: string) => {
      const button = Array.from(document.querySelectorAll('[role="dialog"] button')).find(b => b.textContent.trim() === name)
      if (!(button instanceof HTMLButtonElement)) throw new Error(`Missing ${name}`)
      button.click()
    }
    marketplace.vm.$emit('installed', plugin)
    await flushPromises()
    expect(document.body.textContent).toContain('Enable demo 2.0.0?')
    click('Not now')
    await flushPromises()
    expect(pluginClient.setPluginActivation).not.toHaveBeenCalled()
    marketplace.vm.$emit('installed', plugin)
    await flushPromises()
    click('Enable')
    await flushPromises()
    expect(pluginClient.setPluginActivation).toHaveBeenCalledWith({
      package: 'demo', version: '2.0.0', enabled: true, hosts: [], allowCredential: false, approvedTypes: [],
    })
  } finally {
    view.unmount()
  }
})

it('requires both the exact host and an explicit credential approval', async () => {
  const plugin = create(PluginVersionSchema, {
    package: 'demo', version: '2.1.0', requestedHosts: ['example.org'],
    credentialRequests: [{ id: 'plugin:demo', label: 'Demo API', origin: 'https://example.org', strategy: 'Bearer', bindings: ['example.orders (required)'] }],
  })
  vi.mocked(pluginClient.listPlugins).mockResolvedValue(create(ListPluginsResponseSchema, { plugins: [plugin] }))
  const view = mount(PluginsView, {
    attachTo: document.body,
    global: { plugins: [createPinia()], stubs: { PluginMarketplace: true } },
  })
  try {
    await flushPromises()
    view.getComponent({ name: 'PluginMarketplace' }).vm.$emit('installed', plugin)
    await flushPromises()
    const [host, type] = document.querySelectorAll<HTMLInputElement>('[role="dialog"] input[type="checkbox"]')
    expect(type?.disabled).toBe(true)
    host?.click()
    await flushPromises()
    expect(type?.disabled).toBe(false)
    expect(type?.checked).toBe(false)
    type?.click()
    await flushPromises()
    Array.from(document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')).find(b => b.textContent.trim() === 'Enable')?.click()
    await flushPromises()
    expect(pluginClient.setPluginActivation).toHaveBeenCalledWith({
      package: 'demo', version: '2.1.0', enabled: true, hosts: ['example.org'], allowCredential: false, approvedTypes: ['plugin:demo'],
    })
  } finally {
    view.unmount()
  }
})

it('lets the administrator add hosts for a credential type without a fixed origin', async () => {
  const plugin = create(PluginVersionSchema, {
    package: 'shop', version: '1.0.0', tenantHosts: true,
    credentialRequests: [{ id: 'plugin:shop', label: 'Shop token', origin: '', strategy: 'Bearer', bindings: ['shop.api (required)'] }],
  })
  vi.mocked(pluginClient.listPlugins).mockResolvedValue(create(ListPluginsResponseSchema, { plugins: [plugin] }))
  vi.mocked(pluginClient.setPluginActivation).mockClear()
  const view = mount(PluginsView, {
    attachTo: document.body,
    global: { plugins: [createPinia()], stubs: { PluginMarketplace: true } },
  })
  try {
    await flushPromises()
    view.getComponent({ name: 'PluginMarketplace' }).vm.$emit('installed', plugin)
    await flushPromises()
    expect(document.body.textContent).toContain('Service URL entered per credential')
    const type = () => document.querySelector<HTMLInputElement>('[role="dialog"] input[value="plugin:shop"]')
    expect(type()?.disabled).toBe(true)
    const input = document.querySelector<HTMLInputElement>('[role="dialog"] input[aria-label="Host name to approve"]')
    if (!input) throw new Error('Missing host input')
    input.value = 'https://Shop.Example.com/rest'
    input.dispatchEvent(new Event('input'))
    input.form?.requestSubmit()
    await flushPromises()
    expect(document.body.textContent).toMatch(/shop\.example\.com\s+added by you/)
    expect(type()?.disabled).toBe(false)
    type()?.click()
    await flushPromises()
    Array.from(document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')).find(b => b.textContent.trim() === 'Enable')?.click()
    await flushPromises()
    expect(pluginClient.setPluginActivation).toHaveBeenCalledWith({
      package: 'shop', version: '1.0.0', enabled: true, hosts: ['shop.example.com'], allowCredential: false, approvedTypes: ['plugin:shop'],
    })
  } finally {
    view.unmount()
  }
})

it('approves a credential type with hosts from credentials without any host', async () => {
  const plugin = create(PluginVersionSchema, {
    package: 'any', version: '1.0.0', hostsFromCredentials: true,
    credentialRequests: [{ id: 'plugin:any', label: 'Shop token', origin: '', strategy: 'Bearer', bindings: ['shop.api (required)'] }],
  })
  vi.mocked(pluginClient.listPlugins).mockResolvedValue(create(ListPluginsResponseSchema, { plugins: [plugin] }))
  vi.mocked(pluginClient.setPluginActivation).mockClear()
  const view = mount(PluginsView, {
    attachTo: document.body,
    global: { plugins: [createPinia()], stubs: { PluginMarketplace: true } },
  })
  try {
    await flushPromises()
    view.getComponent({ name: 'PluginMarketplace' }).vm.$emit('installed', plugin)
    await flushPromises()
    expect(document.body.textContent).toContain('any public HTTPS URL')
    const type = document.querySelector<HTMLInputElement>('[role="dialog"] input[value="plugin:any"]')
    expect(type?.disabled).toBe(false)
    type?.click()
    await flushPromises()
    Array.from(document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')).find(b => b.textContent.trim() === 'Enable')?.click()
    await flushPromises()
    expect(pluginClient.setPluginActivation).toHaveBeenCalledWith({
      package: 'any', version: '1.0.0', enabled: true, hosts: [], allowCredential: false, approvedTypes: ['plugin:any'],
    })
  } finally {
    view.unmount()
  }
})

it('shows short exports for disabled versions and matches palette metadata by exact pin', async () => {
  const digest = 'a'.repeat(64)
  const pin = (kind: string, version: string) => `tenantpkg.demo.${kind}@${version}:${digest}`
  const type = pin('example.hello', '2.0.0')
  vi.mocked(pluginClient.listPlugins).mockResolvedValue(create(ListPluginsResponseSchema, {
    plugins: [
      { package: 'demo', version: '1.0.0', digest, kinds: [pin('example.hello', '1.0.0'), pin('example.other', '1.0.0')] },
      { package: 'demo', version: '2.0.0', digest, enabled: true, kinds: [type] },
    ],
  }))
  vi.mocked(flowClient.listNodeTypes).mockResolvedValue(create(ListNodeTypesResponseSchema, {
    types: [{ type, category: 'Examples', displayName: 'Hello Plugin', description: 'Adds a greeting.' }],
  }))
  const view = mount(PluginsView, { global: { plugins: [createPinia()], stubs: { PluginMarketplace: true, Dialog: true } } })
  await flushPromises()
  const lists = view.findAll('[aria-label="Exported nodes"]')
  expect(lists.map(list => list.findAll('code').map(node => node.text()))).toEqual([
    ['example.hello', 'example.other'], ['example.hello'],
  ])
  expect(lists[0]?.text()).not.toContain('Hello Plugin')
  expect(view.text()).toContain('Hidden from the node palette')
  expect(lists[1]?.text()).toContain('Palette → Examples →')
  expect(lists[1]?.text()).toContain('Hello Plugin')
  expect(lists[1]?.text()).toContain('Adds a greeting.')
  expect(view.text()).toContain(type)
  view.unmount()
})
