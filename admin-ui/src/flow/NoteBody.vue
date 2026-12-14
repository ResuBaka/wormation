<script setup lang="ts">
import { useResizeObserver } from '@vueuse/core'
import { computed, ref, useTemplateRef } from 'vue'
import { renderMarkdown } from '@/lib/markdown'

const props = defineProps<{ text: string; selected: boolean; fontSize: string }>()
const html = computed(() => renderMarkdown(props.text, true))
const body = useTemplateRef('body')
const content = useTemplateRef('content')
const overflow = ref(false)
useResizeObserver([body, content], () => {
  const el = body.value
  overflow.value = !!el && el.scrollHeight > el.clientHeight + 1
})
function click(event: MouseEvent) {
  if (event.target instanceof Element && event.target.closest('a')) event.stopPropagation()
}
</script>

<template>
  <div
    ref="body"
    class="min-h-0 w-full wrap-anywhere"
    :data-font="fontSize"
    :class="selected && overflow ? 'nowheel overflow-y-auto' : ['overflow-hidden', { fade: overflow }]"
    @click="click"
  >
    <div
      ref="content"
      class="note-prose"
    >
      <p
        v-if="html === null"
        class="whitespace-pre-wrap"
      >
        {{ text }}
      </p>
      <!-- eslint-disable vue/no-v-html -- allowlisted by renderMarkdown -->
      <div
        v-else
        v-html="html"
      />
      <!-- eslint-enable vue/no-v-html -->
    </div>
  </div>
</template>

<style scoped>
[data-font] { line-height: 1.45; font-size: 12px; }
[data-font=md] { font-size: 15px; }
[data-font=lg] { font-size: 19px; }
.fade { mask-image: linear-gradient(black 68%, transparent); }
</style>

<style>
.note-prose :is(h1,h2,h3) { font-weight: 650; line-height: 1.25; margin-bottom: .35em; }
.note-prose h1 { font-size: 1.6em; }
.note-prose h2 { font-size: 1.35em; }
.note-prose h3 { font-size: 1.15em; }
.note-prose :is(ul,ol) { padding-left: 1.35em; list-style: disc; }
.note-prose ol { list-style: decimal; }
.note-prose li:has(> input), .note-prose li[data-type=taskItem] { list-style: none; margin-left: -1.3em; }
.note-prose li[data-type=taskItem] { display: flex; gap: .4em; }
.note-prose blockquote { padding-left: .65em; border-left: 3px solid currentColor; }
.note-prose code { background: var(--note-code-bg,var(--muted)); padding: .08em .25em; border-radius: .2em; }
.note-prose pre { white-space: pre-wrap; }
.note-prose a { color: inherit; text-decoration: underline; }
.note-prose hr { margin-block: .6em; }
.note-prose p + p { margin-top: .45em; }
</style>
