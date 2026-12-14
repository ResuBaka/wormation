<script setup lang="ts">
import { computed, ref, watch } from 'vue'

import icon from '@/assets/brand/wormation-icon.svg?no-inline'
import darkClaim from '@/assets/brand/wormation-logo-dark-claim.svg?no-inline'
import dark from '@/assets/brand/wormation-logo-dark.svg?no-inline'
import lightClaim from '@/assets/brand/wormation-logo-light-claim.svg?no-inline'
import light from '@/assets/brand/wormation-logo-light.svg?no-inline'
import { useAppearanceStore } from '@/stores/appearance'

const props = defineProps<{
  variant: 'full' | 'icon' | 'claim'
  height?: number
  theme?: 'light' | 'dark'
}>()

const logoLayouts = {
  full: { aspectRatio: 1100 / 240, defaultHeight: 24 },
  icon: { aspectRatio: 900 / 350, defaultHeight: 36 },
  claim: { aspectRatio: 900 / 520, defaultHeight: 144 },
}

const appearance = useAppearanceStore()
const failed = ref(new Set<string>())
watch(() => [appearance.lightLogoSrc, appearance.darkLogoSrc], () => failed.value.clear())
const custom = computed(() => {
  const mode = props.theme ?? appearance.resolved.mode
  const candidates = mode === 'dark'
    ? [appearance.darkLogoSrc, appearance.lightLogoSrc]
    : [appearance.lightLogoSrc, appearance.darkLogoSrc]
  return candidates.find(src => src && !failed.value.has(src))
})
function failedImage(event: Event) {
  if (event.target instanceof HTMLImageElement) failed.value.add(event.target.src)
}
const logoHeight = computed(() => props.height ?? logoLayouts[props.variant].defaultHeight)
const logoWidth = computed(() => Math.round(logoHeight.value * logoLayouts[props.variant].aspectRatio))
const logoAlt = computed(() => props.variant === 'claim' ? 'Wormation — Low-code AI automation · Built with Rust' : 'Wormation')
const instanceHeight = computed(() => props.height ?? (props.variant === 'claim' ? 40 : 24))
</script>

<template>
  <img
    v-if="custom"
    :key="custom"
    :src="custom"
    :height="instanceHeight"
    :style="{
      '--instance-logo-width': `${Math.round(instanceHeight * 569 / 128)}px`,
      '--instance-logo-mobile-width': `${Math.round(instanceHeight * (variant === 'icon' ? 2.5 : 569 / 128))}px`,
    }"
    class="block w-auto max-w-(--instance-logo-mobile-width) object-contain md:max-w-(--instance-logo-width)"
    alt="Wormation"
    @error="failedImage"
  >
  <img
    v-else-if="variant === 'icon'"
    :src="icon"
    :width="logoWidth"
    :height="logoHeight"
    alt="Wormation"
  >
  <template v-else>
    <img
      v-if="theme !== 'dark'"
      :src="variant === 'claim' ? lightClaim : light"
      :width="logoWidth"
      :height="logoHeight"
      :class="{ 'dark:hidden': !theme }"
      :alt="logoAlt"
    >
    <img
      v-if="theme !== 'light'"
      :src="variant === 'claim' ? darkClaim : dark"
      :width="logoWidth"
      :height="logoHeight"
      :class="{ 'hidden dark:block': !theme }"
      :alt="logoAlt"
    >
  </template>
</template>
