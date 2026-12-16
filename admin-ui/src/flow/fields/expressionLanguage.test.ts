import { create } from '@bufbuild/protobuf'
import { acceptCompletion, autocompletion, CompletionContext, startCompletion } from '@codemirror/autocomplete'
import { EditorState } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { describe, expect, it, vi } from 'vitest'

import { ExpressionFunctionSchema } from '@/gen/wormation/v1/flow_pb'
import { activeCall, expressionCompletion, firstArgument } from './expressionLanguage'

const functions = [
  create(ExpressionFunctionSchema, {
    name: 'toJson', signature: 'toJson(value)', methodSignature: 'toJson()', group: 'Types',
  }),
  create(ExpressionFunctionSchema, {
    name: 'join', signature: 'join(array, separator?)', methodSignature: 'join(separator?)', group: 'Arrays',
  }),
  create(ExpressionFunctionSchema, { name: 'now', signature: 'now()', group: 'Dates' }),
]

describe('Expression function completion', () => {
  it('offers the current transform value without inventing a collection index', () => {
    const state = EditorState.create({ doc: '{{ $' })
    const context = new CompletionContext(state, state.doc.length, true)
    const names = (transform: boolean) => expressionCompletion(context, functions, [], [], false, transform)?.options.map(o => o.label)
    expect(names(false)).not.toContain('$value')
    expect(names(true)).toContain('$value')
    expect(names(true)).not.toContain('$index')
  })
  it('selects the complete first argument of inserted examples', () => {
    const example = 'chunk(["a,b", 2], 2)'
    const { start, end } = firstArgument(example)
    expect(example.slice(start, end)).toBe('["a,b", 2]')
  })
  it('tracks the active parameter across nested method calls, arrays and quoted commas', () => {
    const add = create(ExpressionFunctionSchema, {
      name: 'add', methodSignature: 'add(amount, unit, timezone?)', group: 'Dates',
      parameters: [{ label: 'date' }, { label: 'amount' }, { label: 'unit', choices: ['minutes', 'days'] }],
    })
    const hint = activeCall('$now.startOf("day").add(length(["a,b", 2]), "min', [add])
    expect(hint?.parameter?.label).toBe('unit')
    expect(hint?.argument).toBe('"min')
    expect(hint?.signature).toBe(add.methodSignature)
  })
  it.each([
    ['{{ toJ| }}', '{{ toJson(|) }}'],
    ['{{ upper(toJ|) }}', '{{ upper(toJson(|)) }}'],
    ['{{ toJ|($json) }}', '{{ toJson(|$json) }}'],
    ['{{ toJ|son|($json) }}', '{{ toJson(|$json) }}'],
    ['{{ $json.toJ| }}', '{{ $json.toJson()| }}'],
    ['{{ $input.jo| }}', '{{ $input.join(|) }}'],
    ['{{ no| }}', '{{ now()| }}'],
  ])('completes %s as %s (| marks the cursor or selection)', async (before, after) => {
    const anchor = before.indexOf('|')
    const end = before.indexOf('|', anchor + 1)
    const view = new EditorView({
      doc: before.replaceAll('|', ''),
      selection: { anchor, head: end === -1 ? anchor : end - 1 },
      extensions: autocompletion({
        override: [(context) => expressionCompletion(context, functions, [], [])],
        interactionDelay: 0,
      }),
    })
    try {
      expect(startCompletion(view)).toBe(true)
      await vi.waitFor(() => expect(acceptCompletion(view)).toBe(true))
      expect(view.state.doc.toString()).toBe(after.replace('|', ''))
      expect(view.state.selection.main.anchor).toBe(after.indexOf('|'))
    } finally {
      view.destroy()
    }
  })
})
