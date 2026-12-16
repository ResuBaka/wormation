import { pickedCompletion, type Completion, type CompletionContext, type CompletionResult } from '@codemirror/autocomplete'
import { StreamLanguage } from '@codemirror/language'

import type { ExpressionFunction } from '@/gen/wormation/v1/flow_pb'
import type { DataField } from '../dataMapping'
import { MAX_EXPRESSION_BYTES } from './expressionValue'

// Keep template text outside braces uncolored. Quotes and nested object
// literals inside a placeholder cannot end it.
export const expressionLanguage = StreamLanguage.define({
  startState: () => ({ inside: false, braces: 0, quote: '' }),
  token(stream, state) {
    if (!state.inside) {
      if (stream.match('{{')) {
        state.inside = true
        return 'meta'
      }
      stream.match(/^(?:[^{]+|\{(?!\{))/u)
      return null
    }
    if (!state.quote && state.braces === 0 && stream.match('}}')) {
      state.inside = false
      return 'meta'
    }
    if (state.quote || stream.match(/^['"]/u)) {
      state.quote ||= stream.current()
      while (!stream.eol()) {
        const char = stream.next()
        if (char === '\\') stream.next()
        else if (char === state.quote) {
          state.quote = ''
          break
        }
      }
      return 'string'
    }
    if (stream.eatSpace()) return null
    if (stream.match(/^\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/u)) return 'number'
    if (stream.match(/^(?:true|false)(?![\p{L}\p{N}_$])/u)) return 'bool'
    if (stream.match(/^null(?![\p{L}\p{N}_$])/u)) return 'null'
    if (stream.match(/^[\p{L}_$][\p{L}\p{N}_$]*(?=\s*\()/u)) return 'variableName.function'
    if (stream.match(/^\$[\p{L}\p{N}_$]*/u)) return 'variableName'
    if (stream.match(/^[\p{L}_][\p{L}\p{N}_$]*/u)) return 'propertyName'
    const char = stream.next()
    if (char === '{') state.braces++
    if (char === '}') state.braces = Math.max(0, state.braces - 1)
    if (char && '+-*/%?!<>=&|:'.includes(char)) return 'operator'
    return char && '{}[]().,'.includes(char) ? 'punctuation' : 'invalid'
  },
})

export function activeExpression(text: string, onClose?: (from: number, to: number) => void): { start: number; quote: string } | undefined {
  let start = -1
  let quote = ''
  let braces = 0
  for (let i = 0; i < text.length; i++) {
    const char = text[i]
    if (start < 0) {
      if (char === '{' && text[i + 1] === '{') start = ++i + 1
    } else if (quote) {
      if (char === '\\') i++
      else if (char === quote) quote = ''
    } else if (char === '"' || char === "'") {
      quote = char
    } else if (char === '{') {
      braces++
    } else if (char === '}') {
      if (braces) braces--
      else if (text[i + 1] === '}') {
        onClose?.(start - 2, i + 2)
        start = -1
        i++
      }
    }
  }
  return start < 0 ? undefined : { start, quote }
}

const memberPath = /((?:\$json|\$run\.input|\$\("(?:\\.|[^"\\])*"\)\.item\.json)(?:\.[\p{L}_$][\p{L}\p{N}_$]*|\[(?:"(?:\\.|[^"\\])*"|\d+)\])*)(\.[\p{L}\p{N}_$]*|\[\d*|\["(?:\\.|[^"\\])*)$/u
const collectionCall = /\b(?:mapBy|filterBy|findBy)\s*\(/u
const roots = ['$json', '$input', '$run', '$vars', '$now', '$itemIndex']

function functionCompletion(fn: ExpressionFunction, method: boolean, prefix = ''): Completion {
  const detail = method ? fn.methodSignature : fn.signature
  const name = `${prefix}${fn.name}`
  return {
    label: fn.name, detail, info: fn.description, type: 'function',
    apply(view, completion, from, to) {
      const { state } = view
      const selection = state.selection.main
      const end = to === selection.from ? selection.to : to
      const opening = /^\s*\(/u.exec(state.sliceDoc(end))
      const insert = opening ? name : `${name}()`
      const offset = opening?.[0].length ?? (detail.endsWith('()') ? 2 : 1)
      view.dispatch({
        changes: { from, to: end, insert },
        selection: { anchor: from + name.length + offset },
        annotations: pickedCompletion.of(completion),
        userEvent: 'input.complete',
        scrollIntoView: true,
      })
    },
  }
}

// Select a complete literal (including quoted commas or nested collections) after insertion.
export function firstArgument(example: string) {
  const start = example.indexOf('(') + 1
  if (!start) return { start: 0, end: example.length }
  let quote = ''
  let depth = 0
  for (let i = start; i < example.length; i++) {
    const c = example[i]
    if (quote) {
      if (c === '\\') i++
      else if (c === quote) quote = ''
    } else if (c === '"' || c === "'") quote = c
    else if (!depth && (c === ',' || c === ')')) return { start, end: i }
    else if (c === '[' || c === '{' || c === '(') depth++
    else if (c === ']' || c === '}' || c === ')') depth--
  }
  return { start, end: example.length }
}

// Keep commas inside nested calls, arrays, objects and strings out of the parent argument count.
export function activeCall(prefix: string, functions: readonly ExpressionFunction[]) {
  const stack: { name: string; method: boolean; index: number; start: number }[] = []
  let quote = ''
  for (let i = 0; i < prefix.length; i++) {
    const c = prefix[i]
    if (quote) {
      if (c === '\\') i++
      else if (c === quote) quote = ''
    } else if (c === '"' || c === "'") quote = c
    else if (c === '(' || c === '[' || c === '{') {
      let end = i
      while (end && /\s/u.test(prefix[end - 1] ?? '')) end--
      let start = end
      while (start && /\w/u.test(prefix[start - 1] ?? '')) start--
      stack.push({ name: c === '(' ? prefix.slice(start, end) : '', method: prefix[start - 1] === '.', index: 0, start: i + 1 })
    } else if (c === ')' || c === ']' || c === '}') stack.pop()
    else if (c === ',') {
      const top = stack.at(-1)
      if (top) { top.index++; top.start = i + 1 }
    }
  }
  const call = stack.at(-1)
  if (!call?.name) return
  const fn = functions.find((f) => f.name === call.name)
  if (!fn) return
  const parameter = fn.parameters?.[call.index + Number(call.method)]
  return { signature: call.method ? fn.methodSignature : fn.signature, parameter, argument: prefix.slice(call.start).trimStart() }
}

export function expressionCompletion(
  context: CompletionContext,
  functions: readonly ExpressionFunction[],
  fields: readonly DataField[],
  nodes: readonly { value: string; label: string }[],
  raw = false,
  transform = false,
): CompletionResult | null {
  if (context.pos > MAX_EXPRESSION_BYTES) return null
  const text = context.state.sliceDoc(0, context.pos)
  const active = activeExpression(raw ? `{{${text}` : text)
  if (!active) return null
  const offset = raw ? 0 : active.start
  const prefix = text.slice(offset)
  const call = activeCall(prefix, functions)
  if (call?.parameter?.choices.length && /^["']?\w*$/u.test(call.argument)) {
    const typed = call.argument.replace(/^["']/u, '')
    const after = context.state.sliceDoc(context.pos)
    // The caret may be before the opening quote or already inside the unit.
    const tail = after.match(call.argument ? /^\w*["']?/u : /^(?:["']\w*["']?|\w*)/u)?.[0] ?? ''
    return {
      from: context.pos - call.argument.length, to: context.pos + tail.length, filter: false,
      options: call.parameter.choices.filter((label) => label.startsWith(typed))
        .map((label) => ({ label, type: 'constant', apply: JSON.stringify(label) })),
    }
  }
  const reference = /\$\(\s*(["']?)([^"'(){}]*)$/u.exec(prefix)
  if (reference) {
    const entered = reference[2] ?? ''
    const from = context.pos - entered.length - (reference[1]?.length ?? 0)
    const suffix = /^(?:["'](?:\s*\))?|\s*\))/u.exec(context.state.sliceDoc(context.pos))
    return {
      from, to: context.pos + (suffix?.[0].length ?? 0), filter: false,
      options: nodes.filter(({ value, label }) => `${label} ${value}`.toLowerCase().includes(entered.toLowerCase()))
        .map(({ value, label }) => ({
          label, detail: value, type: 'variable', apply: `${JSON.stringify(value)})`,
        })),
    }
  }
  const path = memberPath.exec(prefix)
  if (active.quote && !path?.[2]?.startsWith('["')) return null
  const word = context.matchBefore(/[\p{L}\p{N}_$]*/u)
  if (!word) return null
  const receiver = prefix.slice(0, word.from - offset)
  const method = receiver.endsWith('.')
  const date = /(?:\$now|\b(?:now|add|plus|sub|minus|addDays|startOf|fromUnix|parseDate|toIso)\([^()]*\))\.$/u.test(receiver)
  const availableFunctions = functions.filter((fn) => !method || (fn.methodSignature &&
    (!date || (fn.group === 'Dates' && !['today', 'fromUnix'].includes(fn.name)))))
  const parent = path?.[1]
  const suffix = path?.[2]
  if (parent && suffix) {
    const quoted = suffix.startsWith('["')
    const typed = suffix.slice(quoted ? 2 : 1).toLowerCase()
    const after = context.state.sliceDoc(context.pos)
    const closing = /^"?\]/u.exec(after)
    const parentType = fields.find(({ path }) => path === parent)?.type
      ?? (parent === '$json' || parent === '$run.input' ? 'object' : '')
    const methods = suffix.startsWith('.') ? availableFunctions.filter(({ name, group }) => {
      return name.toLowerCase().startsWith(typed) && (group === 'Types' || name === 'length'
        || (parentType === 'array' && (group === 'Arrays' || ['slice', 'min', 'max'].includes(name)))
        || (parentType === 'object' && group === 'Objects')
        || (parentType === 'string' && ['Text', 'Dates'].includes(group))
        || (parentType === 'number' && group === 'Numbers'))
    }).map((fn) => functionCompletion(fn, true, '.')) : []
    return {
      from: context.pos - suffix.length,
      to: context.pos + (suffix.startsWith('[') ? closing?.[0].length ?? 0 : 0),
      filter: false,
      options: [
        ...fields.filter(({ path }) => path.startsWith(`${parent}.`) || path.startsWith(`${parent}[`))
          .filter(({ path, label }) => {
            const child = path.slice(parent.length)
            const segment = /^(?:\.[\p{L}\p{N}_$]+|\[(?:"(?:\\.|[^"\\])*"|\d+)\])$/u.test(child)
            const matchingForm = quoted ? child.startsWith('["') : suffix.startsWith('.') || child.startsWith('[')
            return segment && matchingForm && label.toLowerCase().startsWith(typed)
          }).map((field) => ({
            label: field.label, detail: field.type, info: field.description, type: 'property', apply: field.path.slice(parent.length),
          })),
        ...methods,
      ],
    }
  }
  if (/\$\(\s*(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')\s*\)\.[\p{L}]*$/u.test(prefix)) {
    return { from: word.from, options: ['item', 'all()', 'first()', 'last()', 'linked()'].map((label) => ({ label, type: 'property' })) }
  }
  if (/\$run\.[\p{L}]*$/u.test(prefix)) {
    return { from: word.from, options: ['id', 'input'].map((label) => ({ label, type: 'property' })) }
  }
  if (/\$input\.[\p{L}]*$/u.test(prefix)) {
    const properties = ['length', 'first()', 'last()'].map((label) => ({ label, type: 'property' }))
    const methods = availableFunctions
      .filter(({ name, group }) => group === 'Arrays' && !['first', 'last', 'length'].includes(name))
      .map((fn) => functionCompletion(fn, true))
    return { from: word.from, options: [...properties, ...methods] }
  }
  const options = availableFunctions.map((fn) => functionCompletion(fn, method))
  if (method) return { from: word.from, options }
  if (!context.explicit && word.from === word.to) return null
  return {
    from: word.from,
    options: [
      ...options,
      ...(collectionCall.test(prefix) ? [...roots, '$value', '$index'] : transform ? [...roots, '$value'] : roots).map((label) => ({ label, type: 'variable' })),
      ...(nodes.length ? [{ label: '$(', detail: 'Reference an earlier node', type: 'function' }] : []),
    ],
  }
}
