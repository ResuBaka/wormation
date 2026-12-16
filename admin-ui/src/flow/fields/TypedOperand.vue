<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Input } from '@/components/ui/input'
import { type WorkflowOperator } from './operators'

const props = defineProps<{ id: string; label: string; kind: WorkflowOperator['operand'] | 'array'; value: string; readonly?: boolean }>()
const emit = defineEmits<{ change: [value: string] }>()
function chooseBoolean(event: Event) {
  if (event.target instanceof HTMLSelectElement) emit('change', event.target.value)
}
const parsed = computed(() => {
  try { const result: unknown = JSON.parse(props.value); return result } catch { return undefined }
})
const stringMode = ref(false)
watch(() => props.kind, kind => {
  stringMode.value = kind === 'json' && (props.value === '' || typeof parsed.value === 'string')
}, { immediate: true })
const display = computed(() => stringMode.value && typeof parsed.value === 'string' ? parsed.value : props.value)
function changeMode(value: boolean) {
  if (value && typeof parsed.value !== 'string') emit('change', JSON.stringify(props.value))
  stringMode.value = value
}
const invalid = computed(() => {
  switch (props.kind) {
    case 'array': return Array.isArray(parsed.value) ? '' : 'Enter a JSON array.'
    case 'length': return typeof parsed.value !== 'number' || !Number.isInteger(parsed.value) || parsed.value < 0 ? 'Enter a nonnegative integer.' : ''
    case 'number': return typeof parsed.value !== 'number' || !Number.isFinite(parsed.value) ? 'Enter a finite number.' : ''
    case 'boolean': return !['true','false'].includes(props.value) ? 'Select true or false.' : ''
    case 'timestamp': return !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)$/i.test(props.value) || Number.isNaN(Date.parse(props.value)) ? 'Enter an RFC 3339 timestamp with Z or an explicit offset.' : ''
    case 'json': return parsed.value === undefined ? 'Enter a JSON value, or select String for text.' : ''
    case 'regex': return new TextEncoder().encode(props.value).length > 4096 ? 'Patterns are limited to 4 KiB.' : ''
    default: return ''
  }
})
</script>

<template>
  <div class="space-y-1">
    <select
      v-if="kind === 'boolean'"
      :id="id"
      :aria-label="label"
      class="h-8 w-full rounded-md border bg-background px-2 text-sm"
      :value="value"
      :disabled="readonly"
      @change="chooseBoolean"
    >
      <option
        v-if="invalid"
        :value="value"
        disabled
      >
        {{ value || 'Select…' }}
      </option>
      <option>true</option>
      <option>false</option>
    </select>
    <div
      v-else
      class="flex min-w-0 gap-1"
    >
      <select
        v-if="kind === 'json'"
        aria-label="Membership value format"
        class="rounded-md border bg-background text-sm"
        :disabled="readonly"
        :value="stringMode ? 'String' : 'JSON'"
        @change="changeMode(!stringMode)"
      >
        <option>String</option>
        <option>JSON</option>
      </select>
      <Input
        :id="id"
        class="h-8 min-w-0"
        :aria-label="label"
        :readonly="readonly"
        :aria-invalid="!!invalid"
        :inputmode="kind === 'length' ? 'numeric' : kind === 'number' ? 'decimal' : 'text'"
        :placeholder="kind === 'timestamp' ? '2026-04-01T10:00:00+02:00' : kind === 'regex' ? 'Rust regex without delimiters' : label"
        :model-value="display"
        @update:model-value="emit('change', stringMode ? JSON.stringify(String($event)) : String($event))"
      />
    </div>
    <p
      v-if="invalid"
      role="alert"
      class="text-xs text-destructive"
    >
      {{ invalid }}
    </p>
  </div>
</template>
