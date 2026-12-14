import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, disposePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import { systemClient } from '@/api/client'
import { AppearanceDefaultsSchema, InstanceLogoSchema, InstanceLogoVariant as Variant, SetInstanceLogoResponseSchema } from '@/gen/wormation/v1/system_pb'
import { useAppearanceStore } from '@/stores/appearance'

import InstanceLogoSettings from './InstanceLogoSettings.vue'

vi.mock('@/api/client', () => ({ systemClient: { setInstanceLogo: vi.fn() }, errorMessage: (e: Error) => e.message }))
vi.mock('@vueuse/core', async importOriginal => ({
  ...await importOriginal<typeof import('@vueuse/core')>(),
  useObjectUrl: () => ({ value: undefined }),
}))

const rpc = vi.mocked(systemClient.setInstanceLogo)
const logo = create(InstanceLogoSchema, { mimeType: 'image/png', data: Uint8Array.of(1) })
const darkLogo = create(InstanceLogoSchema, { mimeType: 'image/webp', data: Uint8Array.of(2) })
let pinia: ReturnType<typeof createPinia>
beforeEach(() => {
  rpc.mockReset()
  vi.stubGlobal('createImageBitmap', vi.fn().mockResolvedValue({ width: 120, height: 30, close: vi.fn() }))
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() }))
  pinia = createPinia()
  useAppearanceStore(pinia).setDefaults(create(AppearanceDefaultsSchema, { lightScheme: 2, darkScheme: 2 }))
})
afterEach(() => {
  disposePinia(pinia)
  vi.unstubAllGlobals()
})

function setup() {
  const view = mount(InstanceLogoSettings, { global: { plugins: [pinia] } })
  async function stage(mode: string) {
    const input = view.get(`#file-${mode}`)
    const file = new File(['image'], 'logo.png', { type: 'image/png' })
    Object.defineProperty(input.element, 'files', { value: [file], configurable: true })
    await input.trigger('change')
    await flushPromises()
  }
  async function click(label: string) {
    const button = view.findAll('button').find(b => b.text() === label)
    if (!button) throw Error(label)
    if (button.attributes('type') === 'submit') await view.get('form').trigger('submit')
    else await button.trigger('click')
    await flushPromises()
  }
  return { view, stage, click }
}

it.each(['light', 'dark'])('stages and saves just the %s logo', async mode => {
  const { view, stage, click } = setup()
  expect(view.findAll('[data-scheme]').map(el => el.attributes('data-scheme'))).toEqual(['tokyo-night-day', 'tokyo-night-night'])
  expect(view.text()).toContain('Using default logo')
  await stage(mode)
  rpc.mockResolvedValueOnce(create(SetInstanceLogoResponseSchema, mode === 'light' ? { logo } : { darkLogo }))
  await click('Save logos')
  expect(rpc.mock.calls.map(([r]) => r.variant)).toEqual([mode === 'light' ? Variant.LIGHT : Variant.DARK])
  expect(view.text()).toContain('Using default logo')
  expect(view.text()).toContain(`Custom ${mode} logo`)
  rpc.mockResolvedValueOnce(create(SetInstanceLogoResponseSchema))
  await click(`Reset ${mode} logo`)
  expect(useAppearanceStore(pinia).hasCustomLogo).toBe(false)
})

it('keeps the previous preview when a replacement cannot be decoded', async () => {
  const { view, stage } = setup()
  await stage('dark')
  vi.mocked(createImageBitmap).mockRejectedValueOnce(Error('Invalid image'))
  await stage('dark')
  expect(view.get('[role=alert]').text()).toContain('Could not prepare the dark logo')
  expect(view.text()).toContain('Ready to save')
  expect(rpc).not.toHaveBeenCalled()
})

it('retains the failed slot for retry and resets both saved variants', async () => {
  const { view, stage, click } = setup()
  await stage('light')
  await stage('dark')
  rpc.mockResolvedValueOnce(create(SetInstanceLogoResponseSchema, { logo }))
    .mockRejectedValueOnce(Error('Rejected'))
    .mockResolvedValueOnce(create(SetInstanceLogoResponseSchema, { logo, darkLogo }))
    .mockResolvedValueOnce(create(SetInstanceLogoResponseSchema, { darkLogo }))
    .mockResolvedValueOnce(create(SetInstanceLogoResponseSchema))
  await click('Save logos')
  expect(view.get('[role=alert]').text()).toContain('dark logo: Rejected')
  expect(view.text()).toContain('Ready to save')
  expect(view.text()).toContain('Custom light logo')
  await click('Save logos')
  expect(view.text()).toContain('Custom dark logo')
  await click('Reset all to default')
  expect(rpc.mock.calls.map(([r]) => r.variant)).toEqual([Variant.LIGHT, Variant.DARK, Variant.DARK, Variant.LIGHT, Variant.DARK])
  expect(useAppearanceStore(pinia).hasCustomLogo).toBe(false)
})
