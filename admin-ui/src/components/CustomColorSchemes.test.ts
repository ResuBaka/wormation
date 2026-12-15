import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, disposePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { assistantClient, systemClient } from '@/api/client'
import { presets } from '@/appearance/presets'
import { confirmState, settleConfirm } from '@/composables/useConfirm'
import { GetAssistantSettingsResponseSchema } from '@/gen/wormation/v1/assistant_pb'
import {
  AppearanceDefaultsSchema, ColorSchemeMode, CreateCustomColorSchemeResponseSchema, CustomColorSchemeSchema,
  DeleteCustomColorSchemeResponseSchema, GenerateCustomColorSchemeResponseSchema, UpdateCustomColorSchemeResponseSchema,
} from '@/gen/wormation/v1/system_pb'
import { useAppearanceStore } from '@/stores/appearance'
import CustomColorSchemes from './CustomColorSchemes.vue'

vi.mock('@/stores/auth', () => ({ useAuthStore: () => ({ user: { tenantId: 'test' } }) }))
vi.mock('@/api/client', () => ({
  assistantClient: { getAssistantSettings: vi.fn() },
  systemClient: {
    createCustomColorScheme: vi.fn(), updateCustomColorScheme: vi.fn(),
    deleteCustomColorScheme: vi.fn(), generateCustomColorScheme: vi.fn(),
  },
  errorMessage: (e: Error) => e.message,
}))
const saved = create(CustomColorSchemeSchema, {
  id: '60ea1bf8-a500-436c-b817-d0e2d873ded4', name: 'Cloud', mode: ColorSchemeMode.LIGHT, tokens: presets['default-light'],
})
let pinia: ReturnType<typeof createPinia>
beforeEach(() => {
  vi.resetAllMocks()
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() }))
  pinia = createPinia()
})
afterEach(() => {
  disposePinia(pinia)
  vi.unstubAllGlobals()
})
async function setup(enabled = false) {
  vi.mocked(assistantClient.getAssistantSettings).mockResolvedValue(create(GetAssistantSettingsResponseSchema, { settings: { enabled } }))
  const view = mount(CustomColorSchemes, { global: { plugins: [pinia] } })
  await flushPromises()
  async function click(label: string) {
    const b = view.findAll('button').find(b => b.text() === label)
    if (!b) throw new Error(label)
    await b.trigger('click')
    await flushPromises()
  }
  return { view, click, store: useAppearanceStore(pinia) }
}

it('edits saved schemes, isolates duplicates and confirms deletion of a default', async () => {
  const { view, click, store } = await setup()
  expect(view.text()).not.toContain('Generate with AI')
  await click('New color scheme')
  await view.get('input[maxlength="60"]').setValue('Cloud')
  vi.mocked(systemClient.createCustomColorScheme).mockResolvedValue(create(CreateCustomColorSchemeResponseSchema, { scheme: saved }))
  await click('Save scheme')
  store.setDefaults(create(AppearanceDefaultsSchema, { lightCustomSchemeId: saved.id }))
  await click('Edit')
  await view.get('input[maxlength="60"]').setValue('Sky')
  vi.mocked(systemClient.updateCustomColorScheme).mockResolvedValue(create(UpdateCustomColorSchemeResponseSchema, { scheme: { ...saved, name: 'Sky' } }))
  await click('Save scheme')
  expect(store.defaults.light.label).toBe('Sky')
  await click('Duplicate')
  await view.get('[aria-label="Background"]').setValue('#222222')
  await view.get('[aria-label="Preview on whole app"]').setValue(true)
  expect(document.documentElement.dataset.scheme).toBe('custom-preview')
  expect(store.preview?.tokens.background).toBe('#222222')
  await click('Cancel')
  expect(store.preview).toBeNull()
  expect(store.customSchemes[0]?.tokens?.background).toBe('#ffffff')
  await click('Delete')
  expect(confirmState.message).toContain('revert to Default')
  vi.mocked(systemClient.deleteCustomColorScheme).mockResolvedValue(create(DeleteCustomColorSchemeResponseSchema, { defaults: {} }))
  settleConfirm(true)
  await flushPromises()
  expect(store.defaults.light.id).toBe('default-light')
  view.unmount()
})

it('keeps a generated palette unsaved and restores the page on unmount', async () => {
  const { view, click, store } = await setup(true)
  await click('Generate with AI')
  await view.get('textarea').setValue('Warm')
  vi.mocked(systemClient.generateCustomColorScheme).mockResolvedValueOnce(create(GenerateCustomColorSchemeResponseSchema, {
    suggestedName: 'Warm', tokens: presets['wormatia-light'],
  })).mockRejectedValueOnce(new Error('Budget exhausted'))
  await click('Generate')
  await click('Generate')
  expect(view.text()).toContain('Budget exhausted')
  expect(systemClient.createCustomColorScheme).not.toHaveBeenCalled()
  const preview = view.findAll('input[type="checkbox"]').at(-1)
  if (!preview) throw new Error('Missing preview toggle')
  await preview.setValue(true)
  expect(store.preview?.tokens.primary).toBe('#e2001a')
  view.unmount()
  expect(store.preview).toBeNull()
})
