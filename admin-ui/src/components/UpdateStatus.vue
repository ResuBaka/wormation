<script setup lang="ts">
import { computed } from 'vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { UpdateCheckState as State } from '@/gen/wormation/v1/system_pb'
import { useUpdatesStore } from '@/stores/updates'

defineProps<{ overview?: boolean }>()
const updates = useUpdatesStore()
const status = computed(() => updates.status)
const message = computed(() => {
  const s = status.value
  if (!s) return ''
  switch (s.state) {
    case State.DISABLED: return 'Update checks disabled'
    case State.PENDING: return 'Waiting for first check'
    case State.ERROR: return 'Update check failed'
    case State.UP_TO_DATE: return 'Up to date'
    default: return `${s.releasesBehind} release${s.releasesBehind === 1 ? '' : 's'} behind`
  }
})
</script>

<template>
  <section
    v-if="status || updates.failed"
    class="flex flex-wrap items-start justify-between gap-3 rounded-lg border p-4 text-sm"
  >
    <div
      class="min-w-0 space-y-2"
      aria-live="polite"
    >
      <h2 class="text-base font-semibold">
        {{ overview ? 'Updates' : 'Update status' }}
      </h2>
      <template v-if="status">
        <div class="flex flex-wrap items-center gap-2">
          <span class="font-medium">{{ message }}</span>
          <Badge
            v-if="status.hasSecurityUpdates"
            variant="destructive"
          >
            {{ status.securityReleasesBehind }} security {{ status.securityReleasesBehind === 1 ? 'update' : 'updates' }}
          </Badge>
        </div>
        <p
          v-if="status.installedVersionYanked"
          role="alert"
          class="font-medium text-destructive"
        >
          The running release was yanked upstream. Review the available releases before upgrading.
        </p>
        <div class="flex flex-wrap gap-x-4 gap-y-1 text-muted-foreground">
          <span>Running v{{ status.installedVersion }}</span>
          <span v-if="status.latestVersion">Latest v{{ status.latestVersion }}</span>
          <span v-if="status.checkedAt">Last checked {{ new Date(status.checkedAt).toLocaleString() }}</span>
        </div>
        <p
          v-if="status.lastError"
          class="text-destructive"
        >
          {{ status.lastError }}<span v-if="status.succeededAt">. Showing results from {{ new Date(status.succeededAt).toLocaleString() }}.</span>
        </p>
      </template>
      <p
        v-if="updates.failed"
        class="text-destructive"
      >
        Could not refresh update status.
      </p>
    </div>
    <div class="flex items-center gap-3">
      <RouterLink
        v-if="overview"
        to="/admin/settings/changelog"
        class="underline"
      >View changelog</RouterLink>
      <Button
        v-if="status?.state !== State.DISABLED"
        size="sm"
        variant="outline"
        :disabled="updates.busy"
        @click="updates.checkNow()"
      >
        {{ updates.busy ? 'Checking…' : 'Check now' }}
      </Button>
    </div>
  </section>
</template>
