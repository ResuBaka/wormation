<script setup lang="ts">
import { Circle, Heart, Star } from '@lucide/vue'
import { computed } from 'vue'

import { InternalRatingGlyph } from '@/gen/wormation/v1/table_pb'

const props = defineProps<{ value: number; max: number; glyph: InternalRatingGlyph; color?: string; editable?: boolean; disabled?: boolean }>()
const emit = defineEmits<{ select: [number] }>()
const icon = computed(() => props.glyph === InternalRatingGlyph.HEART ? Heart : props.glyph === InternalRatingGlyph.CIRCLE ? Circle : Star)
</script>

<template>
  <span
    class="inline-flex max-w-full flex-wrap items-center gap-0.5 text-primary-text"
    :style="{ color }"
  >
    <template
      v-for="mark in max"
      :key="mark"
    >
      <button
        v-if="editable"
        type="button"
        class="rounded-sm focus-visible:outline-2 focus-visible:outline-ring"
        :aria-label="`Set rating ${mark} of ${max}`"
        :disabled="disabled"
        @click="emit('select', mark)"
      >
        <component
          :is="icon"
          class="size-3.5"
          :class="mark <= value ? 'fill-current' : 'opacity-65'"
          aria-hidden="true"
        />
      </button>
      <component
        :is="icon"
        v-else
        class="size-3"
        :class="mark <= value ? 'fill-current' : 'opacity-65'"
        aria-hidden="true"
      />
    </template>
  </span>
</template>
