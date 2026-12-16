<script setup lang="ts">
import { Braces, Brackets, CalendarClock, Check, ChevronDown, ChevronLeft, Hash, ToggleLeft, Type } from '@lucide/vue'
import { PopoverRoot, PopoverTrigger, PopoverPortal, PopoverContent } from 'reka-ui'
import { computed, nextTick, ref, watch } from 'vue'
import { Button } from '@/components/ui/button'
import { OPERATORS, type WorkflowOperator } from './operators'

const props = defineProps<{ operators: WorkflowOperator[]; value?: string; readonly?: boolean }>()
const emit = defineEmits<{ select: [value: string] }>()
const icons = { String: Type, Number: Hash, 'Date & Time': CalendarClock, Boolean: ToggleLeft, Array: Brackets, Object: Braces }
const saved = computed(() => props.operators.find(o => o.value === props.value))
const label = computed(() => {
  const legacy = OPERATORS.find(o => o.value === props.value)
  return saved.value ? `${saved.value.type}, ${saved.value.label}` : legacy ? `Automatic (legacy): ${legacy.label}` : props.value
})
const open = ref(false)
const narrow = ref(false)
const search = ref('')
const category = ref<WorkflowOperator['type']>('String')
const active = ref(0)
const browsing = ref(false)
const list = ref<HTMLElement>()
const input = ref<HTMLInputElement>()
const results = computed(() => props.operators.filter(o => `${o.type} ${o.label}`.toLowerCase().includes(search.value.trim().toLowerCase())))
const types = computed(() => [...new Set(results.value.map(o => o.type))])
const operations = computed(() => results.value.filter(o => o.type === category.value))
function scroll() {
  void nextTick(() => list.value?.children[active.value]?.scrollIntoView?.({ block: 'nearest' }))
}
watch(open, show => {
  if (!show) return
  const row = document.activeElement?.closest('[data-filter-field]')
  narrow.value = !!row && row.clientWidth > 0 && row.clientWidth < 280
  search.value = ''
  category.value = saved.value?.type ?? 'String'
  active.value = Math.max(0, operations.value.findIndex(o => o.value === props.value))
  browsing.value = false
  scroll()
})
function searchFor(value: string) {
  search.value = value
  category.value = types.value[0] ?? 'String'
  active.value = 0
  browsing.value = false
  scroll()
}
function browse(type: WorkflowOperator['type']) {
  category.value = type
  active.value = 0
  browsing.value = false
  scroll()
  input.value?.focus()
}
function select(op: WorkflowOperator) {
  emit('select', op.value)
  open.value = false
}
function keyboard(e: KeyboardEvent) {
  if (e.key === 'Enter' && e.target instanceof HTMLButtonElement) return
  if (!types.value.length || !['ArrowUp','ArrowDown','ArrowLeft','ArrowRight','Enter'].includes(e.key)) return
  e.preventDefault()
  e.stopPropagation()
  if (e.key === 'ArrowLeft') browsing.value = true
  else if (e.key === 'ArrowRight') browse(category.value)
  else if (e.key === 'Enter') {
    const op = operations.value[active.value]
    if (browsing.value) browse(category.value)
    else if (op) select(op)
  } else {
    const delta = e.key === 'ArrowUp' ? -1 : 1
    if (browsing.value) {
      const options = types.value
      category.value = options[(options.indexOf(category.value) + delta + options.length) % options.length] ?? category.value
      active.value = 0
    } else active.value = (active.value + delta + operations.value.length) % operations.value.length
    scroll()
  }
}
</script>

<template>
  <PopoverRoot v-model:open="open">
    <PopoverTrigger as-child>
      <Button
        variant="outline"
        type="button"
        class="h-auto min-h-8 min-w-0 self-end justify-start gap-1 px-2 py-1 text-left whitespace-normal"
        :aria-label="label"
        :disabled="readonly"
      >
        <component
          :is="icons[saved.type]"
          v-if="saved"
          class="size-4 shrink-0"
        />
        <span class="min-w-0 wrap-anywhere">{{ saved?.label ?? label }}</span><ChevronDown class="ml-auto shrink-0" />
      </Button>
    </PopoverTrigger>
    <PopoverPortal>
      <PopoverContent
        :class="{ narrow }"
        align="end"
        :side-offset="5"
        :collision-padding="8"
        class="picker z-50 flex max-h-[min(26rem,var(--reka-popover-content-available-height))] w-[min(28rem,calc(100vw-1rem))] flex-col overflow-hidden rounded-md border bg-popover text-sm text-popover-foreground shadow-lg"
        @keydown="keyboard"
      >
        <input
          ref="input"
          type="search"
          aria-label="Search types and operations"
          placeholder="Search types and operations…"
          class="border-b p-3 outline-none focus-visible:ring-inset focus-visible:ring-2 focus-visible:ring-ring"
          :value="search"
          @input="searchFor(input?.value ?? '')"
        >
        <p
          v-if="!types.length"
          role="status"
          class="p-3"
        >
          No matching operations.
        </p>
        <div
          v-else
          class="flex min-h-0"
          :class="{ browsing }"
        >
          <div class="types w-40 shrink-0 overflow-y-auto border-r p-1">
            <button
              v-for="type in types"
              :key="type"
              type="button"
              class="flex w-full items-center gap-2 rounded-sm p-2 text-left hover:bg-accent"
              :class="{ 'bg-accent font-medium': type === category, 'ring-1 ring-inset ring-ring': browsing && type === category }"
              :aria-pressed="type === category"
              @click="browse(type)"
            >
              <component
                :is="icons[type]"
                class="size-4"
              />{{ type }}
            </button>
          </div>
          <div class="operations flex min-w-0 flex-1 flex-col">
            <button
              type="button"
              class="back hidden items-center gap-1 border-b p-2"
              @click="browsing = true"
            >
              <ChevronLeft class="size-4" />{{ category }}
            </button>
            <div
              ref="list"
              role="listbox"
              :aria-label="category"
              class="overflow-y-auto p-1"
            >
              <button
                v-for="(op, index) in operations"
                :key="op.value"
                type="button"
                role="option"
                :aria-selected="op.value === value"
                class="flex w-full items-center justify-between gap-1 rounded-sm p-2 text-left hover:bg-accent"
                :class="{ 'bg-accent': !browsing && active === index }"
                @focus="active = index"
                @click="select(op)"
              >
                {{ op.label }}<Check
                  v-if="op.value === value"
                  class="size-4 shrink-0"
                />
              </button>
            </div>
          </div>
        </div>
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>

<style scoped>
.picker { container-type: inline-size; }
.picker.narrow { width: min(20rem, calc(100vw - 1rem)); }
@container (max-width: 26rem) {
  .picker .types, .picker .browsing .operations { display: none; }
  .picker .browsing .types { display: block; width: 100%; }
  .picker .back { display: flex; }
}
</style>
