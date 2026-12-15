import { base64Encode } from '@bufbuild/protobuf/wire'
import { defineStore } from 'pinia'
import { computed, onScopeDispose, ref, watch } from 'vue'

import { systemClient } from '@/api/client'
import { appearanceStorageKey, cornerRadius, parsePreferences, radiusRem, resolveAppearance, type CornerRadius, type Preferences } from '@/appearance/preferences'
import { platformSchemes, type PlatformSchemes } from '@/appearance/schemes'
import type { AppearanceDefaults, InstanceLogo } from '@/gen/wormation/v1/system_pb'

const defaultRadius = 6

export const useAppearanceStore = defineStore('appearance', () => {
  const media = window.matchMedia('(prefers-color-scheme: dark)')
  const prefersDark = ref(media.matches)
  const preferences = ref<Preferences>(readPreferences())
  const defaults = ref<PlatformSchemes & { radius: CornerRadius }>({ ...platformSchemes(), radius: defaultRadius })
  const lightLogoSrc = ref<string>()
  const darkLogoSrc = ref<string>()
  const hasCustomLogo = computed(() => Boolean(lightLogoSrc.value || darkLogoSrc.value))
  // The account dialog can open on top of a pending platform preview.
  const platformPreview = ref<Preferences>()
  const personalPreview = ref<Preferences>()
  const resolved = computed(() => {
    const active = personalPreview.value ?? platformPreview.value ?? preferences.value
    return {
      ...resolveAppearance(active, defaults.value, prefersDark.value),
      radius: active.radius ?? defaults.value.radius,
    }
  })
  const logoSrc = computed(() => resolved.value.mode === 'dark' ? darkLogoSrc.value : lightLogoSrc.value)

  watch(resolved, ({ mode, scheme, radius }) => {
    const root = document.documentElement
    root.classList.toggle('dark', mode === 'dark')
    root.dataset.scheme = scheme.id
    root.style.setProperty('--radius', radiusRem(radius))
    const color = getComputedStyle(root).getPropertyValue('--theme-color').trim()
    if (color) document.querySelector('meta[name="theme-color"]')?.setAttribute('content', color)
  }, { immediate: true, flush: 'sync' })

  function onSystemChange(event: MediaQueryListEvent) {
    prefersDark.value = event.matches
  }

  function onStorageChange(event: StorageEvent) {
    if (event.storageArea === window.localStorage && (event.key === appearanceStorageKey || event.key === null)) {
      preferences.value = parsePreferences(event.newValue)
    }
  }

  media.addEventListener('change', onSystemChange)
  window.addEventListener('storage', onStorageChange)
  onScopeDispose(() => {
    media.removeEventListener('change', onSystemChange)
    window.removeEventListener('storage', onStorageChange)
  })

  function setPreferences(next: Preferences) {
    preferences.value = next
    try {
      if (next.mode === 'system' && !next.lightScheme && !next.darkScheme && next.radius === undefined) {
        window.localStorage.removeItem(appearanceStorageKey)
      } else {
        window.localStorage.setItem(appearanceStorageKey, JSON.stringify(next))
      }
    } catch {
      // The preference still applies for this page when storage is disabled.
    }
  }

  function setDefaults(next: AppearanceDefaults) {
    defaults.value = {
      ...platformSchemes(next.lightScheme, next.darkScheme),
      radius: cornerRadius(next.cornerRadiusPx) ?? defaultRadius,
    }
  }

  function encode(logo: InstanceLogo | undefined) {
    return logo && logo.data.length > 0
      && ['image/png', 'image/jpeg', 'image/webp'].includes(logo.mimeType)
      ? `data:${logo.mimeType};base64,${base64Encode(logo.data)}`
      : undefined
  }

  function setLogos(light: InstanceLogo | undefined, dark: InstanceLogo | undefined) {
    lightLogoSrc.value = encode(light)
    darkLogoSrc.value = encode(dark)
  }

  async function loadDefaults() {
    const result = await systemClient.getAppearanceDefaults({}, { timeoutMs: 2000 })
    if (!result.defaults) throw new Error('The server did not return appearance defaults.')
    setDefaults(result.defaults)
    setLogos(result.logo, result.darkLogo)
  }

  return {
    preferences, defaults, platformPreview, personalPreview, resolved, setPreferences, loadDefaults, setDefaults, setLogos,
    lightLogoSrc, darkLogoSrc, logoSrc, hasCustomLogo,
  }
})

function readPreferences(): Preferences {
  try {
    return parsePreferences(window.localStorage.getItem(appearanceStorageKey))
  } catch {
    return { mode: 'system' }
  }
}
