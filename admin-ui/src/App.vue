<script setup lang="ts">
import { defineAsyncComponent, ref, watch } from 'vue'
import { useRoute } from 'vue-router'

import AppHeader from '@/components/AppHeader.vue'
import ConfirmHost from '@/components/ConfirmHost.vue'
import NotificationHost from '@/components/NotificationHost.vue'
import { Button } from '@/components/ui/button'
import { provideQuickActions } from '@/composables/useQuickActions'
import { provideGuide } from '@/help/useGuide'
import { useAuthStore } from '@/stores/auth'

const GuideDialog = defineAsyncComponent(() => import('@/help/GuideDialog.vue'))
const route = useRoute()
const auth = useAuthStore()
provideQuickActions()
const { current, close } = provideGuide()
const guideUsed = ref(false)
watch(current, () => { guideUsed.value = true }, { once: true })
watch(() => route.path, () => {
  if (route.name !== 'guide') close()
}, { flush: 'sync' })
watch(() => auth.tenantContextStale, (stale) => {
  if (stale && !auth.hasTenantEdits()) auth.reloadTenant()
})
</script>

<template>
  <div class="flex h-full flex-col">
    <AppHeader
      v-if="!auth.needsTenantSelection"
      :inert="auth.tenantContextStale"
    />
    <div
      v-if="auth.tenantContextStale"
      role="alert"
      class="flex flex-wrap items-center gap-3 border-b bg-muted p-3 text-sm"
    >
      The active tenant changed in another tab. Reload to continue, or switch back in that tab to keep editing here.
      <Button
        size="sm"
        @click="auth.reloadTenant"
      >
        Reload
      </Button>
    </div>
    <main
      class="min-h-0 flex-1"
      :inert="auth.tenantContextStale"
    >
      <RouterView />
    </main>
    <NotificationHost />
    <ConfirmHost />
    <GuideDialog v-if="guideUsed" />
  </div>
</template>
