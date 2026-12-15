import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { credentialClient, pluginClient } from '@/api/client'
import { CredentialSchema, ListCredentialsResponseSchema } from '@/gen/wormation/v1/credential_pb'
import CredentialEditor from './CredentialEditor.vue'
import SimpleSelect from './SimpleSelect.vue'
import type { GetPluginFetchResponse } from '@/gen/wormation/v1/plugin_pb'
import { FetchPluginResponseSchema, GetPluginFetchResponseSchema, ListPluginSourcesResponseSchema, PluginFetchPhase, SearchPluginsResponseSchema } from '@/gen/wormation/v1/plugin_pb'
import PluginMarketplace from './PluginMarketplace.vue'

vi.mock('@/stores/auth', () => ({ useAuthStore: () => ({ administrator: true }) }))
vi.mock('@/api/client', () => ({
  credentialClient: { listCredentials: vi.fn() },
  pluginClient: { listPluginSources: vi.fn(), searchPlugins: vi.fn(), fetchPlugin: vi.fn(), getPluginFetch: vi.fn(), saveMarketplaceInstance: vi.fn() },
  errorMessage: (error: Error) => error.message,
}))

it('keeps private registrations out of public search and fetches no bundles on search', async () => {
  vi.mocked(pluginClient.listPluginSources).mockResolvedValue(create(ListPluginSourcesResponseSchema, {
    discoveryEnabled: true,
    sources: [{ name: 'Private fixture', repository: 'https://private.example/repo' }],
  }))
  vi.mocked(pluginClient.searchPlugins).mockResolvedValue(create(SearchPluginsResponseSchema, {
    partial: true,
    repositories: [{ id: 3n, name: 'example/public', installed: true }, { id: 4n, name: 'example/other' }],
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
  expect(view.text()).toContain('Installed')
  expect(view.text()).toContain('Not installed')
  expect(view.get('a').attributes('href')).toBe('https://github.com/example/public')
  expect(pluginClient.fetchPlugin).not.toHaveBeenCalled()
  view.unmount()
})

it('drops late results and binds repository selection to the selected instance revision', async () => {
  vi.useFakeTimers()
  vi.mocked(pluginClient.listPluginSources).mockResolvedValue(create(ListPluginSourcesResponseSchema, {
    discoveryEnabled: true,
    instances: ['one', 'two'].map(id => ({
      id, name: id, provider: 'gitlab', enabled: true, baseUrl: `https://${id}.example`, revision: 3n,
    })),
  }))
  const fetch = vi.mocked(pluginClient.fetchPlugin).mockResolvedValue(create(FetchPluginResponseSchema, { id: 'query' }))
  const status = vi.mocked(pluginClient.getPluginFetch)
  const reply = (name: string) => create(GetPluginFetchResponseSchema, {
    ready: true, search: { repositories: [{ id: 42n, name }] },
  })
  status.mockImplementationOnce(() => new Promise<GetPluginFetchResponse>(resolve => {
    setTimeout(() => resolve(reply('one/private')), 1500)
  })).mockResolvedValueOnce(reply('org/subgroup/format'))
  const view = mount(PluginMarketplace, {
    props: { installed: [], modelValue: 'Marketplace' },
    global: { stubs: { SegmentedControl: true } },
  })
  try {
    await flushPromises()
    await view.get('select').setValue('one')
    await view.get('input').setValue('private')
    await view.get('form').trigger('submit')
    await vi.advanceTimersByTimeAsync(1000)
    await view.get('select').setValue('two')
    expect(view.get('input').element.value).toBe('')
    await view.get('form').trigger('submit')
    await vi.advanceTimersByTimeAsync(1000)
    await vi.advanceTimersByTimeAsync(500)
    expect(view.get('a').attributes('href')).toBe('https://two.example/org/subgroup/format')
    await view.findAll('button').find(b => b.text() === 'Versions')?.trigger('click')
    expect(fetch.mock.lastCall?.[0].target).toMatchObject({
      case: 'marketplace', value: { instanceId: 'two', revision: 3n, operation: { case: 'repository', value: { id: 42n } } },
    })
  } finally {
    view.unmount()
    vi.useRealTimers()
  }
})

it('edits one of two Forgejo instances without changing its root or the other entry', async () => {
  vi.mocked(pluginClient.listPluginSources).mockResolvedValue(create(ListPluginSourcesResponseSchema, {
    discoveryEnabled: true,
    instances: ['first', 'second'].map(id => ({
      id, name: id, provider: 'forgejo', enabled: true, baseUrl: `https://${id}.example`, revision: 5n,
    })),
  }))
  vi.mocked(credentialClient.listCredentials).mockResolvedValue(create(ListCredentialsResponseSchema, {
    credentials: [
      { id: 'wrong', type: 'forgejoApi', name: 'Other host', publicMeta: { baseUrl: 'https://first.example' } },
      { id: 'basic', type: 'httpBasic', name: 'Git password' },
    ],
  }))
  const view = mount(PluginMarketplace, {
    props: { installed: [], modelValue: 'Marketplace instances' },
    global: { stubs: { SegmentedControl: true, CredentialEditor: true, SimpleSelect: true } },
  })
  await flushPromises()
  await view.findAll('button').filter(b => b.text() === 'Edit')[1]?.trigger('click')
  await flushPromises()
  expect(view.get('input[type="url"]').attributes('disabled')).toBeDefined()
  expect(view.getComponent(SimpleSelect).props('options')).toEqual([{ label: 'Anonymous', value: 'anonymous' }])
  await view.get('[aria-label="Create credential"]').trigger('click')
  const editor = view.getComponent(CredentialEditor)
  expect(editor.props()).toMatchObject({ open: true, allowedTypes: ['forgejoApi'], initialBaseUrl: 'https://second.example', lockBaseUrl: true })
  const credential = create(CredentialSchema, { id: 'api', type: 'forgejoApi', name: 'Read only', publicMeta: { baseUrl: 'https://second.example' } })
  editor.vm.$emit('saved', credential)
  editor.vm.$emit('update:open', false)
  await flushPromises()
  await view.get('[aria-label="Edit credential"]').trigger('click')
  expect(editor.props('credential')).toEqual(credential)
  editor.vm.$emit('saved', create(CredentialSchema, { ...credential, name: 'Updated' }))
  editor.vm.$emit('update:open', false)
  await flushPromises()
  expect(view.getComponent(SimpleSelect).props('options')).toContainEqual({ label: 'Updated', value: 'api' })
  await view.get('input[type="checkbox"]').setValue(false)
  await view.get('form').trigger('submit')
  expect(pluginClient.saveMarketplaceInstance).toHaveBeenCalledWith({
    instance: expect.objectContaining({ id: 'second', revision: 5n, enabled: false, credentialId: 'api', baseUrl: 'https://second.example' }),
  })
  view.unmount()
})

it('derives a new instance URL from its API credential and clears it when switching providers', async () => {
  vi.mocked(pluginClient.listPluginSources).mockResolvedValue(create(ListPluginSourcesResponseSchema, { discoveryEnabled: true }))
  vi.mocked(credentialClient.listCredentials).mockResolvedValue(create(ListCredentialsResponseSchema, {}))
  const view = mount(PluginMarketplace, {
    props: { installed: [], modelValue: 'Marketplace instances' },
    global: { stubs: { SegmentedControl: true, CredentialEditor: true, SimpleSelect: true } },
  })
  await flushPromises()
  await view.findAll('button').find(b => b.text() === 'Add instance')?.trigger('click')
  await view.get('select').setValue('gitlab')
  await flushPromises()
  const editor = view.getComponent(CredentialEditor)
  expect(editor.props('allowedTypes')).toEqual(['gitlabApi'])
  editor.vm.$emit('saved', create(CredentialSchema, { id: 'api', type: 'gitlabApi', publicMeta: { baseUrl: 'https://example.org/dev' } }))
  await flushPromises()
  expect(view.get<HTMLInputElement>('input[type="url"]').element.value).toBe('https://example.org/dev')
  await view.get('select').setValue('forgejo')
  expect(view.get<HTMLInputElement>('input[type="url"]').element.value).toBe('')
  expect(view.getComponent(SimpleSelect).props('modelValue')).toBe('anonymous')
  view.unmount()
})

it('keeps waiting through a long validation and pauses for explicit review', async () => {
  vi.useFakeTimers()
  vi.mocked(pluginClient.listPluginSources).mockResolvedValue(create(ListPluginSourcesResponseSchema, {
    sources: [{ id: 'source', name: 'Example' }],
  }))
  vi.mocked(pluginClient.fetchPlugin).mockResolvedValue(create(FetchPluginResponseSchema, { id: 'job' }))
  const status = vi.mocked(pluginClient.getPluginFetch)
  status.mockResolvedValueOnce(create(GetPluginFetchResponseSchema, {
    ready: true, releases: [{ package: 'example', tag: 'v1.0.0' }],
  })).mockResolvedValueOnce(create(GetPluginFetchResponseSchema, { phase: PluginFetchPhase.DOWNLOADING }))
    .mockResolvedValue(create(GetPluginFetchResponseSchema, {
      phase: PluginFetchPhase.VALIDATING, validationLog: ['0.4s  Compiling with Wasmtime.'],
    }))
  const view = mount(PluginMarketplace, {
    props: { installed: [], modelValue: 'Private sources' },
    global: { stubs: { SegmentedControl: true } },
  })
  try {
    await flushPromises()
    const click = async (label: string) => {
      const button = view.findAll('button').find(b => b.text() === label)
      if (!button) throw new Error(`Missing ${label}`)
      await button.trigger('click')
    }
    const current = () => view.get('[aria-current="step"]').text()
    await click('Refresh versions')
    await vi.advanceTimersByTimeAsync(1000)
    await click('Preview')
    expect(current()).toBe('Queue')
    await vi.advanceTimersByTimeAsync(1000)
    expect(current()).toBe('Download')
    await vi.advanceTimersByTimeAsync(130_000)
    expect(current()).toBe('Validate')
    expect(view.get('details').element.open).toBe(true)
    expect(view.get('[role="log"]').text()).toContain('Compiling with Wasmtime.')
    expect(view.text()).not.toContain('Install version')
    status.mockResolvedValue(create(GetPluginFetchResponseSchema, {
      ready: true, validationLog: ['132.0s  Component loaded.'],
      preview: { package: 'example', version: '1.0.0', origin: { tag: 'v1.0.0' } },
    }))
    await vi.advanceTimersByTimeAsync(3000)
    expect(current()).toBe('Review')
    expect(view.get('details').element.open).toBe(false)
    expect(view.get('[role="log"]').text()).toContain('Component loaded.')
    expect(view.text()).toContain('Install version')
  } finally {
    view.unmount()
    vi.useRealTimers()
  }
})
