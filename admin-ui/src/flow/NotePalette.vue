<script setup lang="ts">
import { computed } from 'vue'
import { Check } from '@lucide/vue'
import { NOTE_COLORS, STICKY_NOTE_KINDS, changeKind, stickyNote } from './stickyNote'
import type { Config } from './schema'

const props = defineProps<{ config: Config }>()
const emit = defineEmits<{ change: [Config] }>()
const note = computed(() => stickyNote(props.config))
</script>

<template>
  <div class="flex flex-wrap items-center gap-1">
    <div
      class="flex items-center"
      role="group"
      aria-label="Note type"
    >
      <button
        v-for="type in STICKY_NOTE_KINDS"
        :key="type.kind"
        type="button"
        :aria-label="type.label"
        :title="type.label"
        :aria-pressed="type.kind === note.type.kind"
        class="rounded p-1.5 hover:bg-accent aria-pressed:bg-secondary aria-pressed:ring-1 aria-pressed:ring-ring"
        @click="emit('change', changeKind(config, type.kind))"
      >
        <component
          :is="type.icon"
          class="size-4"
        />
      </button>
    </div>
    <div
      class="flex gap-1 px-1"
      role="group"
      aria-label="Background presets"
    >
      <button
        v-for="preset in NOTE_COLORS"
        :key="preset.name"
        type="button"
        :aria-label="`${preset.name} background`"
        :title="preset.name"
        :aria-pressed="preset.name === note.color"
        class="grid size-5 place-items-center rounded-full text-black hover:ring-1 aria-pressed:ring-2 aria-pressed:ring-ring"
        :style="{ backgroundColor: preset.hex }"
        @click="emit('change', { ...config, color: preset.name })"
      >
        <Check
          v-if="preset.name === note.color"
          class="size-3.5"
        />
      </button>
    </div>
  </div>
</template>
