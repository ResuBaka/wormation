<script setup lang="ts">
import { Check } from '@lucide/vue'
import { DropdownMenuItem, DropdownMenuItemIndicator, DropdownMenuLabel, DropdownMenuRadioGroup, DropdownMenuRadioItem } from 'reka-ui'
import TenantAvatar from '@/components/TenantAvatar.vue'

import type { TenantMembership } from '@/gen/wormation/v1/team_pb'

defineProps<{
  tenants: readonly TenantMembership[]
  activeTenantId: string
  disabled: boolean
}>()
const emit = defineEmits<{ select: [tenantId: string] }>()
</script>

<template>
  <DropdownMenuLabel class="px-2 py-1 text-xs font-medium text-muted-foreground">
    Switch tenant
  </DropdownMenuLabel>
  <DropdownMenuRadioGroup
    :model-value="activeTenantId"
    aria-label="Switch tenant"
  >
    <DropdownMenuRadioItem
      v-for="tenant in tenants"
      :key="tenant.id"
      :value="tenant.id"
      :disabled="disabled || !tenant.canSwitch"
      class="relative cursor-default rounded-sm py-1.5 pr-2 pl-8 outline-none wrap-anywhere data-highlighted:bg-accent data-highlighted:text-accent-foreground data-disabled:opacity-50"
      @select="emit('select', tenant.id)"
    >
      <DropdownMenuItemIndicator class="absolute top-2 left-2">
        <Check class="size-4" />
      </DropdownMenuItemIndicator>
      <TenantAvatar
        :tenant="tenant"
        class="mr-1 size-5"
      />
      {{ tenant.name }}
      <span class="block text-xs text-muted-foreground">{{ tenant.slug }} · {{ tenant.role }} {{ tenant.canSwitch ? '' : '· SSO required' }}</span>
      <span class="line-clamp-2 text-xs text-muted-foreground">{{ [tenant.description, ...tenant.tags].filter(Boolean).join(' · ') }}</span>
    </DropdownMenuRadioItem>
  </DropdownMenuRadioGroup>
  <DropdownMenuItem
    v-if="tenants.length > 1"
    as-child
    :disabled="disabled"
  >
    <RouterLink
      to="/select-tenant"
      class="block rounded-sm px-2 py-2 data-highlighted:bg-accent"
    >All tenants…</RouterLink>
  </DropdownMenuItem>
</template>
