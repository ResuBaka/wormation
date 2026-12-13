<script lang="ts">
import DOMPurify from 'dompurify'
import { Marked } from 'marked'

const markdown = new Marked({
  breaks: true,
  renderer: {
    html({ text }) {
      return text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
    },
    image({ text }) {
      // Keep the description without loading an external image.
      return this.text({ type: 'text', raw: text, text: text || 'Image' })
    },
  },
})

const allowedTags = [
  'a', 'blockquote', 'br', 'code', 'del', 'em', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'hr',
  'input', 'li', 'ol', 'p', 'pre', 'strong', 'table', 'tbody', 'td', 'th', 'thead', 'tr', 'ul',
]
const allowedAttributes = ['align', 'checked', 'disabled', 'href', 'start', 'title', 'type']
</script>

<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{ text: string }>()
const html = computed(() => {
  if (!DOMPurify.isSupported) return null
  try {
    return DOMPurify.sanitize(markdown.parse(props.text, { async: false }), {
      ALLOWED_TAGS: allowedTags,
      ALLOWED_ATTR: allowedAttributes,
    })
  } catch {
    // Keep the reply readable if unusually deep Markdown exceeds the parser's stack.
    return null
  }
})
</script>

<template>
  <p
    v-if="html === null"
    class="wrap-anywhere whitespace-pre-wrap text-sm"
  >
    {{ text }}
  </p>
  <!-- eslint-disable vue/no-v-html -- The rendered Markdown is sanitized by DOMPurify. -->
  <div
    v-else
    class="chat-reply overflow-x-auto wrap-anywhere text-sm leading-relaxed"
    v-html="html"
  />
  <!-- eslint-enable vue/no-v-html -->
</template>

<style scoped>
@reference "../style.css";

.chat-reply > :deep(* + *),
.chat-reply :deep(li > * + *) {
  @apply mt-2;
}

.chat-reply :deep(h1),
.chat-reply :deep(h2) {
  @apply text-base font-semibold;
}

.chat-reply :deep(h3),
.chat-reply :deep(h4),
.chat-reply :deep(h5),
.chat-reply :deep(h6) {
  @apply font-semibold;
}

.chat-reply :deep(ul) {
  @apply list-disc ps-5;
}

.chat-reply :deep(ol) {
  @apply list-decimal ps-5;
}

.chat-reply :deep(a) {
  @apply text-primary-text underline underline-offset-2;
}

.chat-reply :deep(blockquote) {
  @apply border-s-2 ps-3 text-muted-foreground;
}

.chat-reply :deep(input[type="checkbox"]) {
  @apply me-1 align-middle;
}

.chat-reply :deep(:not(pre) > code) {
  @apply rounded bg-muted px-1;
}

.chat-reply :deep(pre) {
  @apply overflow-x-auto rounded-md bg-muted p-3 text-xs;
}

.chat-reply :deep(table) {
  @apply w-full border-collapse text-start;
}

.chat-reply :deep(th),
.chat-reply :deep(td) {
  @apply border px-2 py-1;
}

.chat-reply :deep(th) {
  @apply bg-muted font-medium;
}
</style>
