<script setup lang="ts">
import { computed, useId } from 'vue'

import type { Scheme } from '@/appearance/schemes'
import { Select, SelectContent, SelectGroup, SelectLabel, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'

const props = defineProps<{
  label: string
  schemes: readonly Scheme[]
  platformDefault?: Scheme
  disabled?: boolean
}>()
const model = defineModel<string>()
const id = useId()
const selectedValue = computed(() => model.value ?? (props.platformDefault ? 'platform' : undefined))
const options = computed(() => {
  const schemes = props.schemes.map((scheme) => ({ ...scheme, value: scheme.id }))
  const platform = props.platformDefault
  if (!platform) return schemes
  return [{ ...platform, value: 'platform', label: `Platform default (${platform.label})` }, ...schemes]
})
const selected = computed(() => options.value.find(({ value }) => value === selectedValue.value))
const groups = computed(() => props.schemes.some(s => s.source === 'custom') ? [
  { label: '', items: options.value.filter(o => o.value === 'platform') },
  { label: 'Built-in', items: options.value.filter(o => o.value !== 'platform' && o.source === 'builtin') },
  { label: 'Custom', items: options.value.filter(o => o.value !== 'platform' && o.source === 'custom') },
] : [{ label: '', items: options.value }])
</script>

<template>
  <div class="grid gap-1.5">
    <label
      :for="id"
      class="text-sm font-medium"
    >{{ label }}</label>
    <Select
      :model-value="selectedValue"
      :disabled="disabled"
      @update:model-value="(value) => typeof value === 'string' && (model = value === 'platform' ? undefined : value)"
    >
      <SelectTrigger
        :id="id"
        class="w-full"
      >
        <SelectValue>
          <span
            v-if="selected"
            class="flex items-center gap-2"
          >
            <span
              class="scheme-swatch"
              :data-scheme="selected.id"
              aria-hidden="true"
            />
            {{ selected.label }}
          </span>
        </SelectValue>
      </SelectTrigger>
      <SelectContent>
        <SelectGroup
          v-for="group in groups"
          :key="group.label"
        >
          <SelectLabel v-if="group.label">
            {{ group.label }}
          </SelectLabel>
          <SelectItem
            v-for="scheme in group.items"
            :key="scheme.value"
            :value="scheme.value"
            :text-value="scheme.label"
          >
            <span class="flex items-center gap-2">
              <span
                class="scheme-swatch"
                :data-scheme="scheme.id"
                aria-hidden="true"
              />
              {{ scheme.label }}
            </span>
          </SelectItem>
        </SelectGroup>
      </SelectContent>
    </Select>
  </div>
</template>

<style scoped>
.scheme-swatch {
  flex: 0 0 2rem;
  height: 0.875rem;
  border: 1px solid var(--border);
  border-radius: 0.25rem;
  background: linear-gradient(to right,
    var(--background) 0 33.33%, var(--foreground) 33.33% 66.67%, var(--primary) 66.67%);
}
</style>
