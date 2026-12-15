<script setup lang="ts">
import { computed } from 'vue'

import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'

export type Option = { value: string; label: string; disabled?: boolean }

defineOptions({ inheritAttrs: false })
const props = defineProps<{ options: Option[]; placeholder?: string; id?: string; size?: 'sm' | 'default'; disabled?: boolean }>()
const model = defineModel<string | undefined>()
const selected = computed(() => props.options.find(({ value }) => value === model.value))
</script>

<template>
  <Select
    :model-value="model"
    :disabled="disabled"
    @update:model-value="model = $event as string"
  >
    <SelectTrigger
      v-bind="$attrs"
      :id="id"
      :size="size ?? 'sm'"
      class="w-full min-w-0"
    >
      <SelectValue
        v-if="$slots.selected && selected"
        :placeholder="placeholder ?? 'Select…'"
      >
        <slot
          name="selected"
          :option="selected"
        />
      </SelectValue>
      <SelectValue
        v-else
        class="min-w-0 truncate"
        :placeholder="placeholder ?? 'Select…'"
      />
    </SelectTrigger>
    <SelectContent>
      <SelectItem
        v-for="o in options"
        :key="o.value"
        :value="o.value"
        :disabled="o.disabled"
      >
        <slot
          name="option"
          :option="o"
        >
          {{ o.label }}
        </slot>
      </SelectItem>
    </SelectContent>
  </Select>
</template>
