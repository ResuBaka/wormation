<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { errorMessage, versionClient } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import type { RetentionPolicy } from '@/gen/wormation/v1/version_pb'

const props = defineProps<{ flowId?: string; readonly?: boolean; compact?: boolean }>()
const reviewing = ref(false)
const policy = ref<RetentionPolicy>()
const pending = ref<Record<string, string>>({})
const offset = ref(0)
const busy = ref(false)
const error = ref('')
const saved = ref(false)
const fields = [
  { key: 'successDays', label: 'Successful snapshots', unit: 'days' },
  { key: 'successCount', label: 'Successful snapshots', unit: 'per flow' },
  { key: 'failureDays', label: 'Failed and cancelled', unit: 'days' },
  { key: 'failureCount', label: 'Failed and cancelled', unit: 'per flow' },
  { key: 'revisions', label: 'Saved revisions', unit: 'per flow', special: 'unlimited', suggestion: '20' },
  { key: 'flowMB', label: 'Snapshot storage per flow', unit: 'MB', special: 'off', suggestion: '100' },
  { key: 'tenantGB', label: 'Tenant snapshot storage', unit: 'GB', special: 'off', suggestion: '20' },
]
const shown = computed(() => fields.filter(field => !props.flowId || field.key !== 'tenantGB'))
const editable = computed(() => !props.readonly && !(props.flowId && policy.value?.legacy))
const changes = computed(() => Object.fromEntries(shown.value.flatMap(({ key }) => {
  const value = pending.value[key] ?? 'inherit'
  return value === (policy.value?.overrides[key] ?? 'inherit') ? [] : [[key, value]]
})))
const dirty = computed(() => Object.keys(changes.value).length > 0)
function size(bytes: bigint) {
  return `${(Number(bytes) / 1e6).toLocaleString(undefined, { maximumFractionDigits: 2 })} MB`
}
function setPolicy(value?: RetentionPolicy) {
  if (!value) throw new Error('Retention settings unavailable.')
  policy.value = value
  pending.value = { ...value.overrides }
}
async function load(page = 0) {
  const flowId = props.flowId
  busy.value = true
  error.value = ''
  saved.value = false
  try {
    const result = await versionClient.getRetention({ flowId, offset: page })
    if (flowId !== props.flowId) return
    setPolicy(result.policy)
    offset.value = page
  } catch (cause) {
    if (flowId === props.flowId) error.value = errorMessage(cause)
  } finally {
    if (flowId === props.flowId) busy.value = false
  }
}
watch(() => props.flowId, () => {
  reviewing.value = false
  policy.value = undefined
  void load()
}, { immediate: true })

async function save() {
  const current = policy.value
  const flowId = props.flowId
  if (!current || !editable.value || busy.value) return
  const adopt = current.legacy
  if (!reviewing.value) return
  reviewing.value = false
  busy.value = true
  error.value = ''
  saved.value = false
  try {
    const result = await versionClient.updateRetention({ flowId, changes: changes.value, revision: current.revision, adopt })
    if (flowId !== props.flowId) return
    setPolicy(result.policy)
    offset.value = 0
    saved.value = true
  } catch (cause) {
    if (flowId === props.flowId) error.value = errorMessage(cause)
  } finally {
    if (flowId === props.flowId) busy.value = false
  }
}
</script>

<template>
  <section
    class="space-y-4 text-sm"
    :class="{ 'p-5': !flowId && !compact }"
  >
    <p
      v-if="error"
      role="alert"
      class="text-destructive"
    >
      {{ error }}
      <Button
        variant="link"
        @click="load()"
      >
        Reload settings
      </Button>
    </p>
    <p v-if="!policy && busy">
      Loading retention…
    </p>
    <template v-if="policy">
      <template v-if="!compact">
        <h1
          v-if="!flowId"
          class="text-2xl font-semibold"
        >
          Retention for {{ policy.name }}
        </h1>
        <p class="max-w-prose text-muted-foreground">
          The first limit reached expires execution details. Storage pressure can shorten either outcome’s history.
          Statistics remain for the life of the flow. The current published version stays available even outside the revision limit.
        </p>
      </template>
      <p v-if="policy.legacy">
        Current policy: {{ policy.legacyDays }} days or {{ policy.legacyCount }} snapshots per flow across all outcomes. Unlimited revisions.
        <span v-if="!flowId">Review the proposed limits below before switching.</span>
      </p>
      <p
        v-else-if="compact"
        class="text-muted-foreground"
      >
        Success: {{ policy.effective.successDays }} days / {{ policy.effective.successCount }} snapshots.
        Failed or cancelled: {{ policy.effective.failureDays }} days / {{ policy.effective.failureCount }} snapshots.
        Revisions: {{ policy.effective.revisions }}. Flow budget: {{ policy.effective.flowMB === 'off' ? 'off' : `${policy.effective.flowMB} MB` }}.
      </p>
      <template v-if="!compact">
        <fieldset
          v-if="!policy.legacy || !flowId"
          :disabled="busy || reviewing"
          class="divide-y"
        >
          <div
            v-for="field in shown"
            :key="field.key"
            class="flex flex-wrap items-center justify-between gap-2 py-3"
          >
            <div>
              <div class="font-medium">
                {{ field.label }} ({{ field.unit }})
              </div>
              <small class="text-muted-foreground">
                {{ flowId ? 'Tenant' : 'Built-in' }} default: {{ policy.defaults[field.key] }}
                <template v-if="!policy.legacy"> · Current: {{ policy.effective[field.key] }} ({{ policy.overrides[field.key] ? 'override' : 'inherited' }})</template>
              </small>
            </div>
            <div
              v-if="editable"
              class="flex flex-wrap items-center gap-2"
            >
              <Button
                size="sm"
                variant="outline"
                @click="pending[field.key] === undefined ? pending[field.key] = policy.defaults[field.key] : delete pending[field.key]"
              >
                {{ pending[field.key] === undefined ? 'Override' : flowId ? 'Use tenant default' : 'Use built-in default' }}
              </Button>
              <template v-if="pending[field.key] !== undefined">
                <Button
                  v-if="field.special"
                  size="sm"
                  variant="secondary"
                  @click="pending[field.key] = pending[field.key] === field.special ? field.suggestion ?? '' : field.special"
                >
                  {{ pending[field.key] === field.special ? 'Set limit' : field.special }}
                </Button>
                <span v-if="pending[field.key] === field.special">{{ field.special }}</span>
                <Input
                  v-else
                  v-model="pending[field.key]"
                  class="w-28"
                  inputmode="numeric"
                  :aria-label="`${field.label} (${field.unit})`"
                />
              </template>
            </div>
          </div>
        </fieldset>
        <Button
          v-if="editable && !reviewing"
          :disabled="busy || (!dirty && !policy.legacy)"
          @click="reviewing = true"
        >
          {{ policy.legacy ? dirty ? 'Adopt edited limits' : 'Adopt recommended limits' : 'Save retention' }}
        </Button>
        <div
          v-if="reviewing"
          role="group"
          aria-label="Confirm retention"
          class="space-y-3 rounded-md border border-destructive/40 p-3"
        >
          <strong>Change retention for {{ flowId ? 'flow' : 'tenant' }} “{{ policy.name }}”?</strong>
          <p v-if="!flowId">
            Only inherited fields change. The tenant storage limit applies to all flows.
          </p>
          <p>Shorter limits permanently delete older snapshots or restore points during cleanup. Increasing limits later cannot recover them. Execution statistics remain.</p>
          <Button
            variant="outline"
            @click="reviewing = false"
          >
            Cancel
          </Button>
          <Button
            variant="destructive"
            class="ms-2"
            @click="save"
          >
            {{ policy.legacy ? 'Adopt limits' : 'Save retention' }}
          </Button>
        </div>
        <span
          v-if="saved && !dirty"
          role="status"
          class="ms-2"
        >Retention saved.</span>
        <h2 class="font-semibold">
          Estimated snapshot size
        </h2>
        <p>
          {{ size(policy.bytes) }}
          <template v-if="!flowId && policy.effective.tenantGB && policy.effective.tenantGB !== 'off'">
            of {{ policy.effective.tenantGB }} GB
          </template>
          · {{ policy.measured }} of {{ policy.snapshots }} snapshots measured.
          <span v-if="policy.measured < policy.snapshots">Storage cleanup waits for accounting to finish.</span>
        </p>
        <div
          v-if="!flowId"
          class="divide-y"
        >
          <div
            v-for="row in policy.usage"
            :key="row.flowId"
            class="flex flex-wrap justify-between gap-2 py-2"
          >
            <RouterLink
              class="underline"
              :to="{ name: 'flow', params: { id: row.flowId }, query: { retention: '1' } }"
            >{{ row.name }}</RouterLink>
            <span class="tabular-nums">{{ row.snapshots }} snapshots · {{ size(row.bytes) }} · {{ row.flowMb === 'off' ? 'No flow budget' : `${row.flowMb} MB budget` }}</span>
          </div>
          <div
            v-if="offset || policy.more"
            class="flex gap-2 pt-2"
          >
            <Button
              :disabled="busy || dirty || !offset"
              variant="outline"
              @click="load(offset - 20)"
            >
              Previous
            </Button>
            <Button
              :disabled="busy || dirty || !policy.more"
              variant="outline"
              @click="load(offset + 20)"
            >
              Next
            </Button>
          </div>
        </div>
      </template>
    </template>
  </section>
</template>
