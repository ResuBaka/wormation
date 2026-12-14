<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import { errorMessage, teamClient } from '@/api/client'
import { safeDestination } from '@/api/session'
import AppLogo from '@/components/AppLogo.vue'
import TenantAvatar from '@/components/TenantAvatar.vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import GuideLink from '@/help/GuideLink.vue'
import { tenantSearchText } from '@/lib/tenantLogos'
import { useAuthStore } from '@/stores/auth'

const auth = useAuthStore()
const route = useRoute()
const destination = computed(() => safeDestination(route.query.redirect))
const query = ref('')
const error = ref('')
const loading = ref(true)
const provider = ref('')
const controller = new AbortController()
const blocked = computed(() => auth.tenants.length > 0 && !auth.tenants.some(t => t.canSwitch))
const filtered = computed(() => auth.tenants.filter(t => tenantSearchText(t).toLowerCase().includes(query.value.trim().toLowerCase())))

async function enter(id: string) {
  error.value = ''
  try {
    await auth.switchTenant(id, destination.value)
  } catch (e) {
    error.value = `Could not open this tenant. ${errorMessage(e)}`
  }
}

async function load() {
  loading.value = true
  query.value = error.value = ''
  const { signal } = controller
  try {
    const { tenants } = await teamClient.listTenants({}, { signal, timeoutMs: 8000 })
    if (signal.aborted) return
    auth.tenants = tenants
    const eligible = tenants.filter(t => t.canSwitch)
    if (auth.needsTenantSelection && eligible.length === 1 && eligible[0]) await enter(eligible[0].id)
    if (blocked.value) {
      const info: unknown = await fetch('/auth/oidc', { signal }).then(r => r.json()).catch(() => null)
      provider.value = info && typeof info === 'object' && 'label' in info && typeof info.label === 'string' ? info.label : ''
    }
  } catch (e) {
    error.value = `Could not load tenants. ${errorMessage(e)}`
  } finally {
    loading.value = false
  }
}

async function signOut() {
  try {
    await auth.logout()
  } finally {
    window.location.replace('/login')
  }
}
onMounted(load)
onUnmounted(() => controller.abort())
</script>

<template>
  <div class="h-full overflow-auto bg-muted/25">
    <section class="mx-auto grid max-w-4xl gap-5 px-4 py-8 sm:py-14">
      <AppLogo
        variant="claim"
        class="mx-auto max-w-full"
      />
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="min-w-0">
          <h1 class="text-2xl font-semibold">
            Select tenant
          </h1>
          <p class="text-sm wrap-anywhere text-muted-foreground">
            Signed in as {{ auth.user?.email }}
          </p>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <RouterLink
            v-if="!auth.needsTenantSelection"
            to="/flows"
            class="text-sm underline"
          >Back to Flows</RouterLink>
          <GuideLink v-else />
          <Button
            size="sm"
            variant="outline"
            :disabled="!!auth.switchingTenant"
            @click="signOut"
          >
            Sign out
          </Button>
        </div>
      </div>
      <p
        v-if="loading"
        role="status"
      >
        Loading tenants…
      </p>
      <template v-else>
        <p
          v-if="error"
          role="alert"
          class="text-destructive"
        >
          {{ error }}
        </p>
        <p
          v-else-if="!auth.tenants.length"
          role="status"
        >
          No tenant assigned yet. Ask a team administrator for an invitation, then refresh.
        </p>
        <div
          v-else-if="blocked"
          class="space-y-3"
        >
          <p>All your tenants require single sign-on (SSO). Sign in through your organization to continue.</p>
          <Button
            v-if="provider"
            as="a"
            :href="`/auth/oidc/start?next=${encodeURIComponent(destination)}`"
          >
            Sign in with {{ provider }}
          </Button>
        </div>
        <Input
          v-if="auth.tenants.length > 5"
          v-model="query"
          type="search"
          aria-label="Filter tenants"
          placeholder="Search names, slugs, descriptions or tags"
        />
        <p
          v-if="query && !filtered.length"
          role="status"
        >
          No matching tenants.
        </p>
        <div class="grid gap-3 sm:grid-cols-2">
          <button
            v-for="tenant in filtered"
            :key="tenant.id"
            type="button"
            class="flex min-w-0 items-start gap-4 rounded-xl border bg-card p-4 text-left shadow-sm enabled:cursor-pointer enabled:hover:border-primary focus-visible:ring-2 focus-visible:ring-ring disabled:bg-muted/50"
            :disabled="!tenant.canSwitch || tenant.id === auth.user?.tenantId || !!auth.switchingTenant"
            @click="enter(tenant.id)"
          >
            <TenantAvatar
              :tenant="tenant"
              class="size-10 rounded-md bg-muted p-1 text-2xl"
            />
            <span class="grid min-w-0 gap-1 wrap-anywhere">
              <span class="font-semibold">{{ tenant.name }}</span>
              <span class="text-sm text-muted-foreground">{{ tenant.slug }}</span>
              <span class="flex flex-wrap gap-1">
                <Badge variant="secondary">{{ tenant.role }}</Badge>
                <Badge v-if="tenant.id === auth.user?.tenantId">Active</Badge>
                <Badge
                  v-else-if="!tenant.canSwitch"
                  variant="outline"
                >SSO required</Badge>
                <span
                  v-else-if="auth.switchingTenant === tenant.id"
                  role="status"
                >Opening…</span>
              </span>
              <span
                v-if="tenant.description"
                class="line-clamp-3 text-sm"
              >{{ tenant.description }}</span>
              <span class="flex flex-wrap gap-1">
                <Badge
                  v-for="tag in tenant.tags"
                  :key="tag"
                  variant="outline"
                  class="max-w-full whitespace-normal"
                >{{ tag }}</Badge>
              </span>
            </span>
          </button>
        </div>
        <Button
          class="justify-self-start"
          variant="outline"
          :disabled="!!auth.switchingTenant"
          @click="load"
        >
          Refresh tenants
        </Button>
      </template>
    </section>
  </div>
</template>
