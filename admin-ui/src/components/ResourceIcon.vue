<script setup lang="ts">
import { computed, ref, shallowRef, watch, type Component } from 'vue'

import { canonicalIconId, emojiGlyph, fallbackGlyphs, loadGlyph, type IconFallback } from '@/lib/resource-icons/glyphs'

const props = defineProps<{ icon?: string; fallback: IconFallback }>()
const glyph = shallowRef<Component>()
const requested = computed(() => props.icon ? canonicalIconId(props.icon) : undefined)
const emoji = computed(() => requested.value && emojiGlyph(requested.value))
const pending = ref(false)
const displayed = computed(() => {
  if (emoji.value || glyph.value) return requested.value
  return pending.value ? undefined : props.fallback
})

watch([requested, () => props.fallback], ([id, fallback], _, onCleanup) => {
  glyph.value = undefined
  pending.value = !!id && id !== fallback && !emojiGlyph(id)
  if (!pending.value || !id) return
  let active = true
  onCleanup(() => { active = false })
  void loadGlyph(id).then((component) => {
    if (active) glyph.value = component
  }).catch(() => {
    // Keep the default glyph if the asset cannot be loaded.
  }).finally(() => {
    if (active) pending.value = false
  })
}, { immediate: true })
</script>

<template>
  <span
    :data-resource-icon="displayed"
    aria-hidden="true"
    class="inline-flex size-4 shrink-0 items-center justify-center align-middle"
  >
    <span
      v-if="emoji"
      class="text-[1em] leading-none"
    >{{ emoji }}</span>
    <component
      :is="glyph ?? fallbackGlyphs[fallback]"
      v-else-if="!pending"
      class="size-full"
    />
  </span>
</template>
