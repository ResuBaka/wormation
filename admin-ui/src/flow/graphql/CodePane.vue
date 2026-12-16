<script setup lang="ts">
import { onMounted, onBeforeUnmount, ref, watch } from 'vue'
import { autocompletion } from '@codemirror/autocomplete'
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { json } from '@codemirror/lang-json'
import { bracketMatching } from '@codemirror/language'
import { EditorView, keymap, lineNumbers } from '@codemirror/view'
import { graphql, updateSchema } from 'cm6-graphql'
import type { GraphQLSchema } from 'graphql'
import { codeAppearance } from '../fields/codeAppearance'

const props = defineProps<{ label: string; schema?: GraphQLSchema; document?: boolean }>()
const model = defineModel<string>({ required: true })
const host = ref<HTMLElement>()
let view: EditorView | undefined
onMounted(() => {
  view = new EditorView({
    parent: host.value, doc: model.value,
    extensions: [
      codeAppearance, history(), lineNumbers(), bracketMatching(), EditorView.lineWrapping,
      EditorView.contentAttributes.of({ 'aria-label': props.label }),
      props.document ? [graphql(props.schema), autocompletion({ interactionDelay: 0 })] : json(),
      keymap.of([...defaultKeymap, ...historyKeymap]),
      EditorView.updateListener.of(update => {
        if (update.docChanged) model.value = update.state.doc.toString()
      }),
    ],
  })
})
watch(model, text => {
  if (view && view.state.doc.toString() !== text)
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } })
})
watch(() => props.schema, schema => { if (view && props.document) updateSchema(view, schema) })
onBeforeUnmount(() => view?.destroy())
defineExpose({ cursor: () => view?.state.selection.main.head ?? 0 })
</script>

<template>
  <div
    ref="host"
    class="pane min-w-0 rounded border text-xs"
    @keydown.stop
  />
</template>

<style scoped>
.pane :deep(.cm-editor) { height: 100%; }
.pane :deep(.cm-scroller) { overflow: auto; }
.pane :deep(.cm-gutters) { background: var(--muted); color: var(--muted-foreground); border: none; }
</style>
