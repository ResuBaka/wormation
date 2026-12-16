<script setup lang="ts">
import { ExternalLink } from '@lucide/vue'
import { computed } from 'vue'
import type { MarketplaceInstance } from '@/gen/wormation/v1/plugin_pb'
import { forgeProviders } from '@/lib/forgeCredentials'

const props = defineProps<{ name: string; instance: MarketplaceInstance | undefined; link?: boolean }>()
const source = computed(() => {
  const i = props.instance
  if (!i) return 'GitHub · github.com'
  const url = URL.parse(i.baseUrl)
  const host = url ? url.host + url.pathname.replace(/\/$/, '') : 'Unknown host'
  return `${i.name} · ${forgeProviders.find(p => p.value === i.provider)?.label ?? 'Unknown provider'} · ${host}`
})
const href = computed(() => {
  const i = props.instance
  const root = i && i.provider !== 'github' ? i.baseUrl.replace(/\/$/, '') : 'https://github.com'
  return `${root}/${props.name}`
})
const official = computed(() => {
  if (!/^wormation\/(?!\.{1,2}$)[^/\\?#\s]+$/i.test(props.name)) return null
  const i = props.instance
  if (!i) return 'GitHub'
  if (i.provider === 'forgejo' && /^https:\/\/codeberg\.org(?::443)?\/?$/i.test(i.baseUrl)) return 'Codeberg'
  return null
})
</script>

<template>
  <div class="min-w-0 space-y-1 [overflow-wrap:anywhere]">
    <div class="flex flex-wrap items-center gap-2">
      <a
        v-if="link"
        class="inline-flex min-w-0 items-center gap-1 font-semibold hover:underline"
        :href="href"
        target="_blank"
        rel="noopener noreferrer"
      >{{ name }} <ExternalLink class="size-3.5 shrink-0 text-muted-foreground" /></a>
      <strong v-else>{{ name }}</strong>
      <span
        v-if="official"
        class="rounded-md border px-2 py-0.5 text-xs font-medium"
      >Official<span class="sr-only">: Repository owned by the Wormation organization on {{ official }}</span></span>
      <slot />
    </div>
    <p class="text-muted-foreground">
      Source: {{ source }}
    </p>
  </div>
</template>
