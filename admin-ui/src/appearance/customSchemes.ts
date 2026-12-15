import { create, toJson } from '@bufbuild/protobuf'
import { ColorSchemeMode, CustomColorSchemeTokensSchema, type CustomColorScheme, type CustomColorSchemeTokens } from '@/gen/wormation/v1/system_pb'

export type Mode = 'light' | 'dark'
export type SchemePreview = { mode: Mode; tokens: CustomColorSchemeTokens }
export type Draft = SchemePreview & { name: string; id?: string }
export const core = {
  background: 'Background', card: 'Card surface', foreground: 'Text', muted: 'Muted surface',
  mutedForeground: 'Muted text', border: 'Border', primary: 'Primary accent', primaryForeground: 'Text on primary',
}
export const accents = {
  controlBorder: 'Control border', secondaryAccent: 'Secondary accent', destructive: 'Destructive',
  success: 'Success', info: 'Info', warning: 'Warning', literal: 'Code literal',
}
export const overrides = {
  primaryText: 'Primary text', ring: 'Focus ring', secondary: 'Secondary surface',
  secondaryForeground: 'Secondary text', appHeader: 'Header bar',
}
const variables = {
  background: '--background', card: '--card', foreground: '--foreground', muted: '--muted',
  mutedForeground: '--muted-foreground', border: '--border', primary: '--primary', primaryForeground: '--primary-foreground',
  controlBorder: '--scheme-control', secondaryAccent: '--secondary-accent', destructive: '--destructive',
  success: '--success', info: '--info', warning: '--warning', literal: '--scheme-violet',
  primaryText: '--scheme-primary-text', ring: '--scheme-ring', secondary: '--scheme-secondary',
  secondaryForeground: '--scheme-secondary-text', appHeader: '--app-header',
} satisfies Record<keyof typeof core | keyof typeof accents | keyof typeof overrides, string>

export function normalizeHexColor(value: unknown) {
  return typeof value === 'string' && /^#[\da-f]{6}$/i.test(value) ? value.toLowerCase() : undefined
}

export function normalizeTokens(raw: unknown) {
  if (!raw || typeof raw !== 'object') return
  const result = create(CustomColorSchemeTokensSchema)
  for (const key of Object.keys(variables) as (keyof typeof variables)[]) {
    // Read through the Vue proxy so editing an individual color refreshes the preview.
    const value: unknown = Reflect.get(raw, key)
    if (value === undefined && Object.hasOwn(overrides, key)) continue
    const color = normalizeHexColor(value)
    if (!color) return
    result[key] = color
  }
  return result
}

export function customSchemeDomId(uuid: string) { return `custom-${uuid}` }
export function isCustomSchemeDomId(id: unknown): id is string {
  return typeof id === 'string' && /^custom-[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/.test(id)
}

export function validScheme(s: CustomColorScheme) {
  return isCustomSchemeDomId(customSchemeDomId(s.id)) && !!normalizeTokens(s.tokens)
    && (s.mode === ColorSchemeMode.LIGHT || s.mode === ColorSchemeMode.DARK)
}

export function tokenStyles(raw: CustomColorSchemeTokens) {
  const t = normalizeTokens(raw)
  if (!t) return {}
  // Reset inherited optional overrides in nested previews and swatches.
  return Object.fromEntries((Object.keys(variables) as (keyof typeof variables)[])
    .map(key => [variables[key], t[key] ?? (key === 'appHeader' ? 'transparent' : 'initial')]))
}

export function buildCustomSchemesCss(schemes: readonly CustomColorScheme[], preview?: SchemePreview | null) {
  function rule(id: string, tokens: CustomColorSchemeTokens | undefined) {
    if (!tokens) return ''
    const css = Object.entries(tokenStyles(tokens)).map(([k, v]) => `${k}:${v}`).join(';')
    return css ? `[data-scheme='${id}']{${css}}` : ''
  }
  return schemes.filter(validScheme).map(s => rule(customSchemeDomId(s.id), s.tokens)).join('\n')
    + (preview ? rule('custom-preview', preview.tokens) : '')
}

export function syncCustomSchemesStyleSheet(css: string) {
  let style = document.head.querySelector('style[data-wormation-custom-schemes]')
  if (!css) { style?.remove(); return }
  if (!style) {
    style = document.createElement('style')
    style.setAttribute('data-wormation-custom-schemes', '')
    document.head.append(style)
  }
  if (style.textContent !== css) style.textContent = css
}

export function parseSchemeJson(text: string): Draft {
  const data: unknown = JSON.parse(text)
  if (data && typeof data === 'object' && 'schemaVersion' in data && data.schemaVersion === 1
    && 'mode' in data && (data.mode === 'light' || data.mode === 'dark')
    && 'name' in data && typeof data.name === 'string' && data.name.trim()
    && [...data.name.trim()].length <= 60 && !/\p{Cc}/u.test(data.name) && 'tokens' in data) {
    const tokens = normalizeTokens(data.tokens)
    if (tokens) return { name: data.name.trim(), mode: data.mode, tokens }
  }
  throw new Error('Choose a version 1 color scheme with a name, mode and six-digit hex colors.')
}

export function exportSchemeJson({ name, mode, tokens }: Draft) {
  const data = parseSchemeJson(JSON.stringify({ schemaVersion: 1, name, mode, tokens }))
  return JSON.stringify({ schemaVersion: 1, ...data, tokens: toJson(CustomColorSchemeTokensSchema, data.tokens, { alwaysEmitImplicit: true }) }, null, 2)
}

export function downloadScheme(draft: Draft) {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(new Blob([exportSchemeJson(draft)], { type: 'application/json' }))
  a.download = `${draft.name}.json`
  a.click()
  URL.revokeObjectURL(a.href)
}
