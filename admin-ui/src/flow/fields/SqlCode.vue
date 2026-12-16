<script setup lang="ts">
import { autocompletion, type Completion } from '@codemirror/autocomplete'
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { bracketMatching, indentOnInput } from '@codemirror/language'
import { EditorState, Transaction } from '@codemirror/state'
import { EditorView, keymap, lineNumbers, placeholder } from '@codemirror/view'
import { onMounted, onBeforeUnmount, ref, watch } from 'vue'
import { codeAppearance } from './codeAppearance'
import type { Dialect } from './sql'

const props = defineProps<{
  inputId: string; label: string; example?: string; required?: boolean; dialect: Dialect
  expanded?: boolean; readonly?: boolean; names?: Completion[]
}>()
const model = defineModel<string>({ required: true })
const host = ref<HTMLElement>()
const fallback = ref<HTMLTextAreaElement>()
const failed = ref(false)
let editor: EditorView | undefined

onMounted(async () => {
  try {
    const { PostgreSQL, MySQL, MariaSQL, sql } = await import('@codemirror/lang-sql')
    if (!host.value) return
    const dialect = { PostgreSQL, MySQL, MariaDB: MariaSQL }[props.dialect]
    editor = new EditorView({
      parent: host.value, doc: model.value,
      extensions: [
        codeAppearance, lineNumbers(), bracketMatching(), indentOnInput(), history(),
        sql({ dialect, upperCaseKeywords: true }),
        EditorState.readOnly.of(!!props.readonly), EditorView.editable.of(!props.readonly),
        EditorView.contentAttributes.of({
          id: props.inputId, 'aria-label': props.label, 'aria-required': String(!!props.required),
          'aria-readonly': String(!!props.readonly), tabindex: '0',
        }),
        placeholder(props.example ?? ''), EditorView.lineWrapping,
        ...(props.readonly ? [] : [
          autocompletion(), keymap.of([...defaultKeymap, ...historyKeymap]),
          dialect.language.data.of({ autocomplete: (context: import('@codemirror/autocomplete').CompletionContext) => {
            const word = context.matchBefore(/[\w$]*/)
            if (!word || (!context.explicit && !word.text)) return null
            return { from: word.from, options: props.names ?? [] }
          } }),
        ]),
        EditorView.updateListener.of(update => {
          if (update.docChanged && !props.readonly && !update.transactions.some(t => t.annotation(Transaction.remote))) {
            model.value = update.state.doc.toString()
          }
        }),
      ],
    })
    if (props.expanded) editor.focus()
  } catch {
    failed.value = true
  }
})
watch(model, text => {
  if (editor && editor.state.doc.toString() !== text) {
    editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: text }, annotations: Transaction.remote.of(true) })
  }
})
onBeforeUnmount(() => editor?.destroy())
function insert(value: string) {
  if (props.readonly) return
  if (editor) {
    editor.dispatch(editor.state.replaceSelection(value), { scrollIntoView: true, userEvent: 'input.complete' })
    editor.focus()
  } else if (fallback.value) {
    fallback.value.setRangeText(value, fallback.value.selectionStart, fallback.value.selectionEnd, 'end')
    model.value = fallback.value.value
    fallback.value.focus()
  }
}
defineExpose({ insert })
</script>

<template>
  <textarea
    v-if="failed"
    :id="inputId"
    ref="fallback"
    v-model="model"
    :aria-label="label"
    :required="required"
    :placeholder="example"
    :readonly="readonly"
    class="min-h-32 w-full flex-1 border p-2 font-mono"
  />
  <div
    v-else
    ref="host"
    class="min-w-0 overflow-hidden rounded-md border bg-background text-xs"
    :class="expanded ? 'min-h-0 flex-1 [&_.cm-editor]:h-full' : '[&_.cm-content]:min-h-32 [&_.cm-scroller]:max-h-96'"
  />
</template>
