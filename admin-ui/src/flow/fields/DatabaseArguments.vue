<script setup lang="ts">
import { computed } from 'vue'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import ExpressionEditor from './ExpressionEditor.vue'

const props = defineProps<{ value: unknown; outputModes: boolean; readonly?: boolean }>()
const emit = defineEmits<{ change: [unknown[]] }>()
type Argument = { literal?: unknown; expression?: string; mode?: string; invalidJson?: string }
function argument(value: unknown): Argument {
  if (!value || typeof value !== 'object') return {}
  const mode = 'mode' in value && typeof value.mode === 'string' ? value.mode : 'in'
  if ('expression' in value && typeof value.expression === 'string') return { mode, expression: value.expression }
  if ('invalidJson' in value && typeof value.invalidJson === 'string') return { mode, invalidJson: value.invalidJson }
  return { mode, literal: 'literal' in value ? value.literal : undefined }
}
const args = computed<unknown[]>(() => Array.isArray(props.value) ? props.value : [])
const rows = computed(() => args.value.map(argument))
function change(i: number, arg?: Argument) {
  const next = args.value.slice()
  if (arg) next[i] = arg
  else next.splice(i, 1)
  emit('change', next)
}
function direction(i: number, row: Argument, event: Event) {
  if (!(event.target instanceof HTMLSelectElement)) return
  const mode = event.target.value
  if (mode === 'out') change(i, { mode })
  else change(i, row.mode === 'out' ? { mode, literal: '' } : { ...row, mode })
}
function kind(row: Argument) {
  if (row.expression !== undefined) return 'expression'
  if (row.literal === null) return 'null'
  return typeof row.literal === 'string' ? 'string' : 'json'
}
function choose(i: number, mode: string | undefined, event: Event) {
  if (!(event.target instanceof HTMLSelectElement)) return
  const type = event.target.value
  if (type === 'expression') change(i, { mode, expression: '{{ $json.id }}' })
  else change(i, { mode, literal: type === 'string' ? '' : type === 'null' ? null : 0 })
}
function literal(i: number, mode: string | undefined, source: string) {
  try {
    const value: unknown = JSON.parse(source)
    change(i, { mode, literal: value })
  } catch {
    change(i, { mode, invalidJson: source })
  }
}
</script>

<template>
  <fieldset
    class="grid min-w-0 gap-2"
    :disabled="readonly"
  >
    <legend>Ordered arguments</legend>
    <p class="text-xs text-muted-foreground">
      Functions and procedures can write data. Retrying a run can repeat a call.
    </p>
    <div
      v-for="(row, i) in rows"
      :key="i"
      class="grid gap-1 rounded border p-2"
    >
      <div class="flex flex-wrap items-center gap-2">
        {{ i + 1 }}
        <select
          v-if="outputModes || row.mode !== 'in'"
          :aria-label="`Direction ${i + 1}`"
          :value="row.mode"
          @change="direction(i, row, $event)"
        >
          <option value="in">
            IN
          </option>
          <option
            v-if="outputModes"
            value="out"
          >
            OUT
          </option>
          <option
            v-if="outputModes"
            value="inout"
          >
            INOUT
          </option>
        </select>
        <select
          v-if="row.mode !== 'out'"
          :aria-label="`Value type ${i + 1}`"
          :value="kind(row)"
          @change="choose(i, row.mode, $event)"
        >
          <option value="string">
            Text
          </option>
          <option value="json">
            Number / JSON
          </option>
          <option value="null">
            NULL
          </option>
          <option value="expression">
            Expression
          </option>
        </select>
        <Button
          v-if="!readonly"
          size="sm"
          variant="ghost"
          :aria-label="`Remove argument ${i + 1}`"
          @click="change(i)"
        >
          Remove
        </Button>
      </div>
      <template v-if="row.mode !== 'out'">
        <ExpressionEditor
          v-if="row.expression !== undefined && !readonly"
          compact
          :label="`Argument ${i + 1}`"
          :model-value="row.expression"
          @update:model-value="change(i, { mode: row.mode, expression: $event })"
        />
        <code v-else-if="row.expression !== undefined">{{ row.expression }}</code>
        <Input
          v-else-if="typeof row.literal === 'string'"
          :aria-label="`Argument ${i + 1}`"
          :model-value="row.literal"
          @update:model-value="change(i, { mode: row.mode, literal: String($event) })"
        />
        <Input
          v-else-if="kind(row) === 'json'"
          :aria-label="`Argument ${i + 1}`"
          :aria-invalid="row.invalidJson !== undefined"
          :model-value="row.invalidJson ?? JSON.stringify(row.literal)"
          @update:model-value="literal(i, row.mode, String($event))"
        />
      </template>
    </div>
    <Button
      v-if="!readonly"
      variant="outline"
      size="sm"
      :disabled="args.length >= 128"
      @click="change(args.length, { literal: '' })"
    >
      Add argument
    </Button>
  </fieldset>
</template>
