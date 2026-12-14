import { activeExpression } from './expressionLanguage'

type Range = { from: number; to: number }
export type Suggestion = Range & { insert: string }

export function expressionTarget(source: string, selection: Range, raw: boolean) {
  const { from, to } = selection
  if (from < 0 || from > to || to > source.length) return
  if (raw || !source.trim()) {
    return from === to ? { from: 0, to: source.length, wrap: !raw } : { from, to, wrap: !raw }
  }
  const spans: Range[] = []
  const open = activeExpression(source, (from, to) => spans.push({ from, to }))
  if (open) spans.push({ from: open.start - 2, to: source.length })
  const span = spans.find((s) => s.from <= from && to <= s.to)
  if (span) {
    if (from !== to && from >= span.from + 2 && to <= span.to - 2) return { from, to, wrap: false }
    return { ...span, wrap: true }
  }
  if (from !== to && !spans.some((s) => from < s.to && to > s.from)) return { from, to, wrap: true }
}

export function suggestionText(response: string, wrap: boolean) {
  const value = response.trim()
  // Parse the proposed wrapper with the same quote and object rules as the editor.
  const wrapped = value.startsWith('{{') ? value : `{{ ${value} }}`
  let end = 0
  activeExpression(wrapped, (_, to) => { end ||= to })
  const body = wrapped.slice(2, -2).trim()
  if (!body || end !== wrapped.length) throw new Error('Expected one complete expression.')
  return wrap ? `{{ ${body} }}` : body
}
