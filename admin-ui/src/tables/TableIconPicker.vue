<script setup lang="ts">
import { computed, ref, useId } from 'vue'

import { Input } from '@/components/ui/input'
import { findNodeIcon } from '@/lib/icons'
import TableIcon from '@/tables/TableIcon.vue'

const props = defineProps<{ choices: string[]; disabled?: boolean }>()
const model = defineModel<string | undefined>()
const query = ref('')
const id = useId()
const icons = computed(() => [
  { value: undefined, label: 'Default table icon' },
  ...props.choices.filter((icon) => findNodeIcon(icon)).map((value) => ({
    value,
    label: value.split('-').map((word) => word.charAt(0).toUpperCase() + word.slice(1)).join(' '),
  })),
].filter(({ label }) => label.toLowerCase().includes(query.value.trim().toLowerCase())))
</script>

<template>
  <fieldset
    class="space-y-2"
    :disabled="disabled"
  >
    <legend class="mb-1 text-sm font-medium">
      Table icon
    </legend>
    <Input
      v-model="query"
      type="search"
      aria-label="Search table icons"
      placeholder="Search icons"
    />
    <div
      v-if="icons.length"
      class="grid max-h-40 grid-cols-2 gap-1 overflow-y-auto pe-1 sm:grid-cols-3"
    >
      <label
        v-for="icon in icons"
        :key="icon.label"
        class="relative"
      >
        <input
          v-model="model"
          type="radio"
          :name="id"
          :value="icon.value"
          :aria-label="icon.label"
          class="peer absolute inset-0 size-full cursor-pointer opacity-0"
        >
        <span class="flex items-center gap-1.5 rounded-md border border-transparent p-1.5 text-xs peer-checked:border-primary/40 peer-checked:bg-primary/10 peer-focus-visible:outline-2 peer-focus-visible:outline-ring peer-hover:bg-muted">
          <TableIcon
            :icon="icon.value"
            class="size-4 shrink-0"
          />
          {{ icon.label }}
        </span>
      </label>
    </div>
    <p
      v-else
      class="text-sm text-muted-foreground"
    >
      No matching icons.
    </p>
  </fieldset>
</template>
