<script setup lang="ts">
import { computed, useId } from 'vue'

import { cornerRadii, radiusRem, type CornerRadius } from '@/appearance/preferences'
import SimpleSelect from '@/components/SimpleSelect.vue'

const props = defineProps<{ label: string; platformDefault?: CornerRadius; disabled?: boolean }>()
const model = defineModel<CornerRadius>()
const id = useId()
const options = computed(() => {
  const choices = cornerRadii.map(radius => ({
    value: radiusRem(radius),
    label: radius === 0 ? 'Square (0rem)' : radiusRem(radius),
  }))
  if (props.platformDefault !== undefined) {
    choices.unshift({ value: 'platform', label: `Platform default (${radiusRem(props.platformDefault)})` })
  }
  return choices
})
</script>

<template>
  <div class="grid gap-1.5">
    <label
      :for="id"
      class="text-sm font-medium"
    >{{ label }}</label>
    <SimpleSelect
      :id="id"
      size="default"
      :disabled="disabled"
      :model-value="model === undefined ? 'platform' : radiusRem(model)"
      :options="options"
      @update:model-value="value => model = cornerRadii.find(radius => radiusRem(radius) === value)"
    >
      <template #option="{ option }">
        <span class="flex items-center gap-2">
          <span
            class="size-4 border border-current"
            :style="{ borderRadius: option.value === 'platform' && platformDefault !== undefined ? radiusRem(platformDefault) : option.value }"
            aria-hidden="true"
          />
          {{ option.label }}
        </span>
      </template>
    </SimpleSelect>
  </div>
</template>
