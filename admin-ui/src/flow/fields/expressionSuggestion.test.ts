import { expect, test } from 'vitest'
import { expressionTarget, suggestionText } from './expressionSuggestion'

test('preserves selected subexpressions, quoted braces and neighboring placeholders', () => {
  const source = 'A {{ "}}" }} B {{ $now }} C'
  const from = source.indexOf('$now')
  const selection = { from, to: from + 4 }
  expect(expressionTarget(source, selection, false)).toEqual({ ...selection, wrap: false })
  expect(expressionTarget(source, { from, to: from }, false)).toEqual({
    from: source.lastIndexOf('{{'), to: source.length - 2, wrap: true,
  })
  expect(expressionTarget(source, { from: 0, to: 0 }, false)).toBeUndefined()
  expect(expressionTarget(source, { from: 0, to: source.length }, false)).toBeUndefined()
})

test('raw expressions stay raw and wrapped suggestions have exactly one placeholder', () => {
  expect(expressionTarget('$now', { from: 1, to: 1 }, true)).toEqual({ from: 0, to: 4, wrap: false })
  expect(suggestionText('{{ $now }}', false)).toBe('$now')
  expect(suggestionText('$now', true)).toBe('{{ $now }}')
  expect(suggestionText('{{ "}}" }}', true)).toBe('{{ "}}" }}')
  for (const invalid of ['', '{{ }}', '{{ $now', '{{ 1 }} {{ 2 }}', '{{ 1 }} text']) {
    expect(() => suggestionText(invalid, true)).toThrow()
  }
})
