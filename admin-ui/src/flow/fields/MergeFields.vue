<script setup lang="ts">
import { Plus, X } from '@lucide/vue'
import { computed } from 'vue'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'

const props = defineProps<{ count: number; modelValue?: unknown }>()
const emit = defineEmits<{ 'update:modelValue': [string[][]] }>()

function isRow(value: unknown): value is string[] {
  return Array.isArray(value) && value.every(path => typeof path === 'string')
}

const rows = computed(() => {
  const value = props.modelValue
  if (!Array.isArray(value) || !value.every(isRow)) return []
  // Preserve hidden paths when temporarily reducing the number of inputs.
  return value.map(row => Array.from({ length: Math.max(props.count, row.length) }, (_, i) => row[i] ?? ''))
})

function update(index: number, port: number, path: string) {
  emit('update:modelValue', rows.value.map((row, i) =>
    i === index ? row.map((current, j) => j === port ? path : current) : row))
}
</script>

<template>
  <div
    v-for="(row, index) in rows"
    :key="index"
    class="grid gap-2 border-t pt-2"
  >
    <div class="flex items-center justify-between">
      <span>And match field {{ index + 2 }}</span>
      <Button
        type="button"
        variant="ghost"
        size="icon"
        :aria-label="`Remove matching field ${index + 2}`"
        @click="emit('update:modelValue', rows.filter((_, i) => i !== index))"
      >
        <X />
      </Button>
    </div>
    <label
      v-for="port in count"
      :key="port"
      class="grid gap-1"
    >
      Field in input {{ port }}
      <Input
        :model-value="row[port - 1]"
        @update:model-value="update(index, port - 1, String($event))"
      />
    </label>
  </div>
  <Button
    type="button"
    variant="outline"
    @click="emit('update:modelValue', [...rows, Array.from({ length: count }, () => '')])"
  >
    <Plus /> Add field
  </Button>
</template>
