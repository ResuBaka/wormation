<script setup lang="ts">
import { Check, Circle, LoaderCircle } from '@lucide/vue'
import { computed, onUnmounted, ref, watch } from 'vue'

const stages = ['Queue', 'Download', 'Validate', 'Review', 'Install'] as const
const props = defineProps<{
  stage: typeof stages[number] | 'Read file' | 'Upload'
  name: string
}>()
const steps = computed(() => props.stage === 'Read file' || props.stage === 'Upload'
  ? ['Read file', 'Upload'] : [...stages])
const index = computed(() => steps.value.indexOf(props.stage))
const messages = {
  Queue: 'Waiting for a worker…',
  Download: 'Downloading the selected version…',
  Validate: 'Compiling and validating the plugin. Large runtimes can take several minutes.',
  Review: 'Ready for review. Check the source and permissions below.',
  Install: 'Verifying and installing this version…',
  'Read file': 'Reading the package…',
  Upload: 'Uploading, validating and installing the package…',
}
const elapsed = ref(0)
let timer: ReturnType<typeof setInterval> | undefined
watch(() => props.stage === 'Review', (paused) => {
  clearInterval(timer)
  if (paused) return
  const start = Date.now()
  elapsed.value = 0
  timer = setInterval(() => { elapsed.value = Math.floor((Date.now() - start) / 1000) }, 1000)
}, { immediate: true })
onUnmounted(() => clearInterval(timer))
</script>

<template>
  <div class="@container space-y-3 rounded-lg border bg-muted/30 p-4 text-sm">
    <div class="flex items-center justify-between gap-3">
      <strong class="font-medium [overflow-wrap:anywhere]">{{ name }}</strong>
      <span
        v-if="stage !== 'Review'"
        class="text-xs tabular-nums text-muted-foreground"
      >{{ Math.floor(elapsed / 60) }}:{{ String(elapsed % 60).padStart(2, '0') }}</span>
    </div>
    <ol
      aria-label="Installation progress"
      class="flex flex-col gap-y-2 @md:flex-row"
    >
      <li
        v-for="(step, i) in steps"
        :key="step"
        class="flex items-center gap-1.5 text-xs last:flex-none not-last:flex-1"
        :aria-current="i === index ? 'step' : undefined"
        :class="i === index ? 'font-semibold text-primary' : 'text-muted-foreground'"
      >
        <Check
          v-if="i < index"
          class="size-4 text-emerald-600 dark:text-emerald-400"
        />
        <LoaderCircle
          v-else-if="i === index && step !== 'Review'"
          class="size-4 motion-safe:animate-spin"
        />
        <Circle
          v-else
          class="size-3"
          :class="{ 'fill-current': i === index }"
        />
        {{ step }}
        <span
          v-if="i < steps.length - 1"
          class="mr-1.5 hidden h-0.5 min-w-3 flex-1 rounded @md:block"
          :class="i < index ? 'bg-emerald-500' : 'bg-border'"
        />
      </li>
    </ol>
    <p
      role="status"
      class="text-muted-foreground"
    >
      {{ messages[stage] }}
    </p>
  </div>
</template>
