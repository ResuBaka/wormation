import { customSchemeDomId, type Mode } from './customSchemes'
import { ColorSchemeMode, type CustomColorScheme, DarkColorScheme, LightColorScheme } from '@/gen/wormation/v1/system_pb'

export interface Scheme {
  source: 'builtin' | 'custom'
  mode: Mode
  customId?: string
  code?: number
  id: string
  label: string
}

const lightCatalog = {
  [LightColorScheme.DEFAULT]: { id: 'default-light', label: 'Default' },
  [LightColorScheme.TOKYO_NIGHT_DAY]: { id: 'tokyo-night-day', label: 'Tokyo Day' },
  [LightColorScheme.CATPPUCCIN_LATTE]: { id: 'catppuccin-latte', label: 'Catppuccin Latte' },
  [LightColorScheme.SOLARIZED_LIGHT]: { id: 'solarized-light', label: 'Solarized Light' },
  [LightColorScheme.MODERN_PULSE_LIGHT]: { id: 'modern-pulse-light', label: 'Modern Pulse Light' },
  [LightColorScheme.WORMATIA]: { id: 'wormatia-light', label: 'Wormatia' },
} as const satisfies Record<Exclude<LightColorScheme, LightColorScheme.UNSPECIFIED>, Pick<Scheme, 'id' | 'label'>>

const darkCatalog = {
  [DarkColorScheme.DEFAULT]: { id: 'default-dark', label: 'Default' },
  [DarkColorScheme.TOKYO_NIGHT_NIGHT]: { id: 'tokyo-night-night', label: 'Tokyo Night' },
  [DarkColorScheme.CATPPUCCIN_FRAPPE]: { id: 'catppuccin-frappe', label: 'Catppuccin Frappé' },
  [DarkColorScheme.CATPPUCCIN_MACCHIATO]: { id: 'catppuccin-macchiato', label: 'Catppuccin Macchiato' },
  [DarkColorScheme.CATPPUCCIN_MOCHA]: { id: 'catppuccin-mocha', label: 'Catppuccin Mocha' },
  [DarkColorScheme.SOLARIZED_DARK]: { id: 'solarized-dark', label: 'Solarized Dark' },
  [DarkColorScheme.MODERN_PULSE_DARK]: { id: 'modern-pulse-dark', label: 'Modern Pulse Dark' },
  [DarkColorScheme.WORMATIA]: { id: 'wormatia-dark', label: 'Wormatia' },
} as const satisfies Record<Exclude<DarkColorScheme, DarkColorScheme.UNSPECIFIED>, Pick<Scheme, 'id' | 'label'>>

export const lightSchemes: Scheme[] = Object.values(LightColorScheme).flatMap((code) =>
  typeof code === 'number' && code !== LightColorScheme.UNSPECIFIED ? [{ ...lightCatalog[code], code, mode: 'light' as const, source: 'builtin' as const }] : [],
)
export const darkSchemes: Scheme[] = Object.values(DarkColorScheme).flatMap((code) =>
  typeof code === 'number' && code !== DarkColorScheme.UNSPECIFIED ? [{ ...darkCatalog[code], code, mode: 'dark' as const, source: 'builtin' as const }] : [],
)

export interface PlatformSchemes {
  light: Scheme
  dark: Scheme
}

export function catalog(mode: Mode, custom: readonly CustomColorScheme[]) {
  const target = mode === 'light' ? ColorSchemeMode.LIGHT : ColorSchemeMode.DARK
  const entries = custom.filter(s => s.mode === target).map((s): Scheme => ({
    id: customSchemeDomId(s.id), customId: s.id, label: s.name, mode, source: 'custom',
  }))
  return [...(mode === 'light' ? lightSchemes : darkSchemes), ...entries]
}

export function platformSchemes(light?: LightColorScheme, dark?: DarkColorScheme, custom: readonly CustomColorScheme[] = [], lightId?: string, darkId?: string): PlatformSchemes {
  function resolve(mode: Mode, code?: number, id?: string) {
    const list = catalog(mode, custom)
    const scheme = list.find(s => id && s.customId === id) ?? list.find(s => code && s.code === code) ?? list[0]
    if (!scheme) throw new Error('Missing built-in schemes')
    return scheme
  }
  return { light: resolve('light', light, lightId), dark: resolve('dark', dark, darkId) }
}
