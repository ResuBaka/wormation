<script setup lang="ts">
import { selectAll } from '@codemirror/commands'
import { json } from '@codemirror/lang-json'
import { EditorState } from '@codemirror/state'
import { EditorView, keymap } from '@codemirror/view'
import { onMounted, onUnmounted, useTemplateRef, watch } from 'vue'

import { codeAppearance } from './fields/codeAppearance'

const props = defineProps<{ text: string }>()
const host = useTemplateRef('host')
let view: EditorView | undefined

const layout = EditorView.theme({
  '&': { maxHeight: '55vh', fontSize: '0.78rem', border: '1px solid var(--border)', borderRadius: '6px' },
  '.cm-scroller': { overflow: 'auto' },
  '.cm-content': { padding: '0.6rem 0' },
  '.cm-line': { padding: '0 0.6rem' },
})

onMounted(() => {
  if (!host.value) return
  view = new EditorView({
    parent: host.value,
    doc: props.text,
    extensions: [
      json(),
      codeAppearance,
      layout,
      EditorState.readOnly.of(true),
      EditorView.editable.of(false),
      EditorView.contentAttributes.of({ 'aria-label': 'JSON data', tabindex: '0' }),
      keymap.of([{ key: 'Mod-a', run: selectAll }]),
    ],
  })
})

watch(() => props.text, (text) => {
  if (!view) return
  view.dispatch({
    changes: { from: 0, to: view.state.doc.length, insert: text },
    selection: { anchor: 0 },
    scrollIntoView: true,
  })
})

onUnmounted(() => view?.destroy())
</script>

<template>
  <div ref="host" />
</template>
