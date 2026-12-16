<script setup lang="ts">
import { ChevronDown, Play, Square } from '@lucide/vue'
import { useElementSize } from '@vueuse/core'
import { computed, inject, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { errorMessage, runClient } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useRunMonitor } from '@/stores/run'
import PanelResizeHandle from '../PanelResizeHandle.vue'
import RunDataPanel from '../RunDataPanel.vue'
import { sqlRunBlocker, sqlRunContext, sqlRunRequest } from './sqlRun'

const props = defineProps<{ nodeId?: string; sql: string }>()
const workspace = inject(sqlRunContext, undefined)
const context = computed(() => workspace?.value?.nodeId === props.nodeId ? workspace?.value : undefined)
const input = ref('{}')
const submitted = shallowRef<{ sql: string; input: string }>()
const expanded = ref(true)
const panes = ref<HTMLElement>()
const { height } = useElementSize(panes)
const preferredHeight = ref<number>()
const availableHeight = computed(() => Math.max(0, Math.floor(height.value) - 10)) // Exclude the divider.
const minHeight = computed(() => Math.min(80, Math.floor(availableHeight.value / 3)))
const maxHeight = computed(() => availableHeight.value - minHeight.value)
const resultHeight = computed(() => Math.min(maxHeight.value,
  Math.max(minHeight.value, preferredHeight.value ?? Math.round(availableHeight.value / 2))))
const pending = ref(false)
const stopping = ref(false)
const failure = ref('')
const monitor = useRunMonitor()
const { runId, status, state, watchError } = monitor
const busy = computed(() => pending.value || (!!runId.value && !watchError.value && (!status.value || monitor.active.value)))
const blocker = computed(() => context.value ? sqlRunBlocker(context.value, props.sql, input.value) : '')
const stale = computed(() => submitted.value && (submitted.value.sql !== props.sql || submitted.value.input !== input.value))
const message = computed(() => failure.value || watchError.value || monitor.nodes.value.get(props.nodeId ?? '')?.error
  || state.value?.run?.error)
let request: AbortController | undefined
function reset() {
  request?.abort()
  monitor.clear()
  pending.value = stopping.value = false
  submitted.value = undefined
  failure.value = ''
}
onScopeDispose(reset)
watch([
  () => context.value?.flowId,
  () => context.value?.nodeId,
  () => context.value?.data.config.credential,
  () => context.value?.data.config.operation,
], reset, { flush: 'sync' })

async function execute() {
  const target = context.value
  if (!target || busy.value || blocker.value || watchError.value) return
  reset()
  const controller = new AbortController()
  request = controller
  pending.value = true
  expanded.value = true
  submitted.value = { sql: props.sql, input: input.value }
  try {
    const result = await runClient.startRun(sqlRunRequest(target, props.sql, input.value), { signal: controller.signal })
    if (!controller.signal.aborted) void monitor.watch(result.runId)
  } catch (error) {
    if (!controller.signal.aborted) failure.value = errorMessage(error)
  } finally {
    if (!controller.signal.aborted) pending.value = false
  }
}

async function stop() {
  const current = request
  if (!current || !runId.value || stopping.value) return
  stopping.value = true
  try {
    await monitor.cancel()
  } catch (error) {
    if (!current.signal.aborted) {
      stopping.value = false
      failure.value = errorMessage(error)
    }
  }
}
</script>

<template>
  <div class="flex min-h-0 min-w-0 flex-1 flex-col">
    <div
      v-if="context"
      class="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 border-b px-3 py-2"
    >
      <Button
        v-if="busy"
        size="sm"
        variant="outline"
        :disabled="pending || stopping"
        @click="stop"
      >
        <Square /> {{ pending ? 'Starting…' : stopping ? 'Stopping…' : 'Stop' }}
      </Button>
      <Button
        v-else-if="watchError && runId"
        size="sm"
        variant="outline"
        @click="monitor.watch(runId)"
      >
        Reconnect
      </Button>
      <Button
        v-else
        size="sm"
        :disabled="!!blocker"
        @click="execute"
      >
        <Play /> Execute
      </Button>
      <label class="flex min-w-0 flex-1 items-center gap-2 text-xs sm:max-w-sm">
        <span class="shrink-0">Test input</span>
        <Input
          v-model="input"
          class="h-8 min-w-16 font-mono md:text-xs"
          spellcheck="false"
          placeholder="{}"
        />
      </label>
      <span class="text-xs text-muted-foreground">{{ blocker || 'Recorded in run history. Closing the editor does not undo database writes.' }}</span>
    </div>
    <div
      ref="panes"
      class="flex min-h-0 flex-1 flex-col"
    >
      <slot />
      <PanelResizeHandle
        v-if="submitted && context && expanded"
        side="top"
        aria-label="Resize SQL results"
        :height="resultHeight"
        :min-height="minHeight"
        :max-height="maxHeight"
        @resize="preferredHeight = $event"
        @reset="preferredHeight = undefined"
      />
      <section
        v-if="submitted && context"
        aria-label="SQL results"
        class="shrink-0 overflow-auto border-t"
        :style="expanded ? { height: `${resultHeight}px` } : undefined"
      >
        <button
          type="button"
          class="sticky top-0 z-10 flex w-full items-center gap-2 bg-muted px-3 py-2 text-left text-xs font-medium"
          :aria-expanded="expanded"
          @click="expanded = !expanded"
        >
          <ChevronDown
            class="size-4"
            :class="{ '-rotate-90': !expanded }"
          />
          <span role="status">Results · {{ watchError ? 'Connection lost' : status || (pending ? 'Starting…' : runId ? 'Queued' : 'Failed') }}</span>
          <span
            v-if="stale"
            class="text-muted-foreground"
          >SQL or input changed since execution</span>
        </button>
        <div
          v-if="expanded && (message || status === 'succeeded')"
          class="p-3 text-sm"
        >
          <p
            v-if="message"
            role="alert"
            class="whitespace-pre-wrap wrap-anywhere text-destructive"
          >
            {{ message }}
          </p>
          <RunDataPanel
            v-if="runId && status === 'succeeded'"
            :key="runId"
            :run-id="runId"
            :node-id="context.nodeId"
            side="output"
            :version="status"
          />
        </div>
      </section>
    </div>
  </div>
</template>
