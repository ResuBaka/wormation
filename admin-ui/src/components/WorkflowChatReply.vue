<script setup lang="ts">
import { computed } from 'vue'
import { renderMarkdown } from '@/lib/markdown'

const props = defineProps<{ text: string }>()
const html = computed(() => renderMarkdown(props.text))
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
