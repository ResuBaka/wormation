<script setup lang="ts">
import { Check, Copy, FileCode, SquareTerminal } from '@lucide/vue'
import { computed, onBeforeUnmount, ref } from 'vue'

import { Button } from '@/components/ui/button'
import { highlight, type SnippetLanguage } from '@/lib/apiAccess'
import { notifyError } from '@/lib/errorNotifications'

const props = defineProps<{ code: string; language: SnippetLanguage; file?: string }>()

const html = computed(() => highlight(props.code, props.language))
const copied = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined

async function copy() {
  try {
    await navigator.clipboard.writeText(props.code)
    copied.value = true
    clearTimeout(timer)
    timer = setTimeout(() => (copied.value = false), 1800)
  } catch {
    notifyError('Could not copy the snippet', { message: 'Check whether this browser allows clipboard access.' })
  }
}

onBeforeUnmount(() => clearTimeout(timer))
</script>

<template>
  <figure class="code-snippet overflow-hidden rounded-lg border border-zinc-800 bg-zinc-950 text-zinc-100 shadow-sm">
    <figcaption class="flex items-center gap-2 border-b border-zinc-800 bg-zinc-900/80 py-1.5 pr-1.5 pl-3 text-xs text-zinc-400">
      <SquareTerminal
        v-if="language === 'shell'"
        class="size-3.5"
        aria-hidden="true"
      />
      <FileCode
        v-else
        class="size-3.5"
        aria-hidden="true"
      />
      <span class="min-w-0 flex-1 truncate font-mono">{{ file ?? language }}</span>
      <Button
        variant="ghost"
        size="sm"
        class="h-7 text-zinc-300 hover:bg-zinc-800 hover:text-zinc-50"
        :aria-label="copied ? 'Copied' : `Copy ${file ?? 'snippet'}`"
        @click="copy"
      >
        <Check
          v-if="copied"
          class="text-emerald-400"
        />
        <Copy v-else />
        {{ copied ? 'Copied' : 'Copy' }}
      </Button>
    </figcaption>
    <!-- eslint-disable-next-line vue/no-v-html -- highlight() escapes all input -->
    <pre class="overflow-x-auto p-4 font-mono text-[13px] leading-relaxed"><code v-html="html" /></pre>
  </figure>
</template>

<style scoped>
.code-snippet :deep(.tok-key) { color: #93c5fd; }
.code-snippet :deep(.tok-string) { color: #86efac; }
.code-snippet :deep(.tok-literal) { color: #fca5a5; }
.code-snippet :deep(.tok-var) { color: #fcd34d; }
.code-snippet :deep(.tok-flag) { color: #c4b5fd; }
.code-snippet :deep(.tok-keyword) { color: #f9a8d4; }
.code-snippet :deep(.tok-comment) { color: #71717a; font-style: italic; }
</style>
