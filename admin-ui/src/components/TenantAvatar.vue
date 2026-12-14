<script setup lang="ts">
import { useElementVisibility } from '@vueuse/core'
import { ref, useTemplateRef, watchEffect } from 'vue'

import ResourceIcon from '@/components/ResourceIcon.vue'
import { tenantLogo, type TenantIdentity } from '@/lib/tenantLogos'

const props = defineProps<{ tenant: TenantIdentity }>()
const visible = useElementVisibility(useTemplateRef('avatar'))
const src = ref<string>()
watchEffect(cleanup => {
  const { id, hasLogo, logoVersion } = props.tenant
  src.value = undefined
  if (!visible.value || !hasLogo || !logoVersion) return
  let active = true
  cleanup(() => { active = false })
  void tenantLogo(id, logoVersion).then(url => {
    if (active) src.value = url
  }).catch(() => { /* Keep the icon when the image is unavailable. */ })
})
</script>

<template>
  <span
    ref="avatar"
    class="inline-flex shrink-0 items-center justify-center align-middle"
    aria-hidden="true"
  >
    <img
      v-if="src"
      :src="src"
      alt=""
      class="size-full object-contain"
      @error="src = undefined"
    >
    <ResourceIcon
      v-else
      :icon="tenant.icon"
      fallback="building-2"
      class="size-full"
    />
  </span>
</template>
