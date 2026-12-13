<script setup lang="ts">
import { computed, ref } from 'vue'
import { Plus } from '@lucide/vue'
import SegmentedControl from '@/components/SegmentedControl.vue'
import { Button } from '@/components/ui/button'
import { discover, isField, key, label, record, type Field } from './mapping'

const props = defineProps<{ fields: Field[]; selected?: Field }>()
const emit = defineEmits<{ add: [field: Field]; review: [fields: Field[]] }>()
const mode = ref('manual')
const name = ref('')
const conversion = ref('copy')
const example = ref('')
const sample = '{\n  "customerId": "007",\n  "active": true\n}'
const types = [
  { value: 'copy', label: 'Keep source type' },
  { value: 'string', label: 'Text' },
  { value: 'integer', label: 'Integer' },
  { value: 'decimal-string', label: 'Decimal as text' },
  { value: 'boolean', label: 'Boolean' },
]
const field = computed(() => {
  const text = name.value.trim()
  if (!text) return {}
  try {
    const path: unknown = text.startsWith('[') ? JSON.parse(text) : [text]
    const value = { path, conversion: conversion.value, type: conversion.value === 'copy' ? 'unknown' : conversion.value }
    if (!isField(value) || value.path.length > 32) throw new Error()
    if (props.fields.some(f => key(f.path) === key(value.path))) return { error: 'This target already exists. Choose it below or use a different name.' }
    return { value }
  } catch {
    return { error: 'Enter a name or a nested path such as ["contact","email"].' }
  }
})
function add() {
  if (!field.value.value) return
  emit('add', field.value.value)
  name.value = ''
}
const inferred = computed(() => {
  if (!example.value.trim()) return {}
  try {
    const input: unknown = JSON.parse(example.value)
    const rows: unknown[] = Array.isArray(input) ? input : [input]
    if (!rows.length || rows.length > 10 || !rows.every(record)) {
      return { error: 'Use one JSON object or a list of up to 10 objects.' }
    }
    const fields = discover(rows)
    return fields.length ? { fields } : { error: 'Include at least one named field, for example {"email":""}.' }
  } catch {
    return { error: 'Invalid JSON. Use double quotes around names and text values.' }
  }
})
</script>

<template>
  <div class="grid min-w-0 gap-2">
    <p
      v-if="!fields.length"
      class="text-xs text-muted-foreground"
    >
      No database needed? Add output fields by name and type, or use an example.
    </p>
    <SegmentedControl
      v-model="mode"
      aria-label="Define target fields"
      :options="[{ value: 'manual', label: 'Add field' }, { value: 'example', label: 'From example' }]"
    />
    <template v-if="mode === 'manual'">
      <div class="grid grid-cols-[repeat(auto-fit,minmax(min(8rem,100%),1fr))] gap-2">
        <label class="grid min-w-0 gap-1 text-xs font-medium">
          Field name
          <input
            v-model="name"
            class="h-9 min-w-0 rounded-md border bg-background px-2 text-sm font-normal"
            placeholder="e.g. customerId"
            :aria-invalid="!!field.error"
            @keydown.enter.prevent="add"
          >
        </label>
        <label class="grid min-w-0 gap-1 text-xs font-medium">
          Data type
          <select
            v-model="conversion"
            aria-label="Target data type"
            class="h-9 min-w-0 rounded-md border bg-background px-1 text-sm font-normal"
          >
            <option
              v-for="type in types"
              :key="type.value"
              :value="type.value"
            >{{ type.label }}</option>
          </select>
        </label>
      </div>
      <p
        v-if="field.error"
        role="alert"
        class="text-xs text-destructive"
      >
        {{ field.error }}
      </p>
      <p
        v-else-if="selected"
        class="break-all text-xs text-muted-foreground"
      >
        Map <code>{{ label(selected.path) }}</code> to <code>{{ name.trim() || 'the new field' }}</code>.
      </p>
      <p
        v-else-if="conversion !== 'copy'"
        class="text-xs text-muted-foreground"
      >
        New rules for this field will use this conversion.
      </p>
      <Button
        size="sm"
        variant="outline"
        :disabled="!field.value"
        @click="add"
      >
        <Plus /> {{ selected ? 'Add and connect' : 'Add target field' }}
      </Button>
    </template>
    <template v-else>
      <label
        for="target-example"
        class="text-xs font-medium"
      >Example output record (JSON)</label>
      <p
        id="target-example-hint"
        class="text-xs text-muted-foreground"
      >
        Paste a record in the shape you want. Only field names and types are used. The example values won’t be saved or copied into your output.
      </p>
      <textarea
        id="target-example"
        v-model="example"
        :placeholder="sample"
        aria-describedby="target-example-hint"
        :aria-invalid="!!inferred.error"
        rows="4"
        spellcheck="false"
        class="w-full rounded-md border bg-background p-2 font-mono text-xs"
      />
      <button
        v-if="!example"
        class="justify-self-start text-xs text-primary underline"
        @click="example = sample"
      >
        Try an example
      </button>
      <p
        v-if="inferred.error"
        role="alert"
        class="text-xs text-destructive"
      >
        {{ inferred.error }}
      </p>
      <template v-if="inferred.fields">
        <p
          role="status"
          class="text-xs font-medium"
        >
          Detected fields ({{ inferred.fields.length }})
        </p>
        <ul class="max-h-24 overflow-auto text-xs">
          <li
            v-for="item in inferred.fields"
            :key="key(item.path)"
            class="flex justify-between gap-2 py-0.5"
          >
            <code class="break-all">{{ label(item.path) }}</code>
            <span class="text-muted-foreground">{{ item.type }}</span>
          </li>
        </ul>
        <Button
          size="sm"
          @click="emit('review', inferred.fields)"
        >
          {{ fields.length ? 'Review replacement' : 'Use detected fields' }}
        </Button>
      </template>
    </template>
  </div>
</template>
