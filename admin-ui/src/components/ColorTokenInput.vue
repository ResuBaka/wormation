<script setup lang="ts">
import { normalizeHexColor } from '@/appearance/customSchemes'
import { Input } from '@/components/ui/input'
defineProps<{ label: string; optional?: boolean }>()
const color = defineModel<string>()
</script>

<template>
  <div class="flex flex-wrap items-center gap-2">
    <span class="mr-auto">{{ label }}</span>
    <label
      v-if="optional"
      class="text-xs"
    >
      <input
        type="checkbox"
        :checked="color !== undefined"
        :aria-label="`Custom ${label}`"
        @change="color = color === undefined ? '#000000' : undefined"
      >
      {{ color === undefined ? 'Automatic' : 'Custom' }}
    </label>
    <template v-if="color !== undefined">
      <input
        v-model="color"
        type="color"
        class="size-8 cursor-pointer"
        :aria-label="`Pick ${label}`"
      >
      <Input
        v-model="color"
        class="w-28 font-mono"
        :aria-label="label"
        :aria-invalid="!normalizeHexColor(color)"
      />
      <span
        v-if="!normalizeHexColor(color)"
        class="w-full text-right text-xs text-destructive"
      >Use #RRGGBB</span>
    </template>
  </div>
</template>
