<script setup lang="ts">
import { create } from '@bufbuild/protobuf'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { toast } from 'vue-sonner'
import { credentialClient, errorMessage, pluginClient } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import SegmentedControl from '@/components/SegmentedControl.vue'
import { useConfirm } from '@/composables/useConfirm'
import {
  PluginSourceSchema,
  PluginRepositorySchema,
  PluginSelectionSchema,
  type FetchPluginRequest,
  type GetPluginFetchResponse,
  type PluginVersion,
  type PluginOrigin,
  type PluginSource,
  type SearchPluginsResponse,
} from '@/gen/wormation/v1/plugin_pb'

const tab = defineModel<string>({ required: true })
const props = defineProps<{ installed: PluginVersion[] }>()
const emit = defineEmits<{ installed: [] }>()
const confirm = useConfirm()
const tabs = ['Installed', 'Marketplace', 'Private sources'].map((value) => ({ value, label: value }))
const sources = ref<PluginSource[]>([])
const credentials = ref<{ id: string; name: string }[]>([])
const discovery = ref(false)
const form = ref<PluginSource>()
const query = ref('')
const results = ref<SearchPluginsResponse>()
const searchPage = ref(0)
type Target = FetchPluginRequest['target']
type Remote = Extract<Target, { case: 'github' | 'sourceId' }>
const remote = ref<Remote>()
const prerelease = ref(false)
const page = ref(0)
type Job = { id: string; data: GetPluginFetchResponse }
const listing = ref<Job>()
const review = ref<Job>()
const accepted = ref(false)
const busy = ref(false)
const error = ref('')
const preview = computed(() => review.value?.data.preview)
const previous = computed(() => props.installed.filter((v) => v.package === preview.value?.package))
const controller = new AbortController()
const signal = controller.signal
onUnmounted(() => controller.abort())

function reset() {
  listing.value = undefined
  review.value = undefined
  remote.value = undefined
  form.value = undefined
  error.value = ''
}
watch(tab, reset, { flush: 'sync' })
async function run(action: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    await action()
  } catch (e) {
    error.value = errorMessage(e)
  } finally {
    busy.value = false
  }
}
async function load() {
  const data = await pluginClient.listPluginSources({}, { signal })
  discovery.value = data.discoveryEnabled
  sources.value = data.sources
}
onMounted(() => run(load))
function search(index: number) {
  return run(async () => {
    reset()
    results.value = undefined
    results.value = await pluginClient.searchPlugins({ query: query.value, page: index }, { signal })
    searchPage.value = index
  })
}
async function fetchJob(target: Target, index = 0): Promise<Job> {
  const { id } = await pluginClient.fetchPlugin({ target, page: index, prerelease: prerelease.value }, { signal })
  for (let i = 0; i < 100; i++) {
    await new Promise((resolve) => setTimeout(resolve, 1000))
    const data = await pluginClient.getPluginFetch({ id }, { signal })
    if (data.error) throw new Error(data.error)
    if (data.ready) return { id, data }
  }
  throw new Error('Fetch still pending. Check worker availability and retry.')
}
function versions(target: Remote, index = 0) {
  return run(async () => {
    reset()
    remote.value = target
    page.value = index
    listing.value = await fetchJob(target, index)
  })
}
function updates(origin: PluginOrigin) {
  if (busy.value) return
  tab.value = origin.sourceId ? 'Private sources' : 'Marketplace'
  prerelease.value = false
  return versions(
    origin.sourceId
      ? { case: 'sourceId', value: origin.sourceId }
      : { case: 'github', value: create(PluginRepositorySchema, { name: origin.repository, id: origin.repositoryId }) },
  )
}
defineExpose({ updates })
function edit(item?: PluginSource) {
  return run(async () => {
    reset()
    form.value = create(PluginSourceSchema, item ? { ...item } : {})
    credentials.value = (await credentialClient.listCredentials({}, { signal })).credentials.filter(
      (c) => c.type === 'httpBasic',
    )
  })
}
function save(source: PluginSource) {
  return run(async () => {
    await pluginClient.savePluginSource({ source }, { signal })
    reset()
    await load()
  })
}
async function remove(source: PluginSource) {
  if (
    !(await confirm({
      title: `Remove ${source.name}?`,
      message: 'Pending previews will expire. Installed versions and grants remain available.',
    }))
  )
    return
  await run(async () => {
    await pluginClient.removePluginSource({ id: source.id }, { signal })
    reset()
    await load()
  })
}
function inspect(listingId: string, index: number) {
  return run(async () => {
    accepted.value = false
    review.value = undefined
    review.value = await fetchJob({ case: 'preview', value: create(PluginSelectionSchema, { listingId, index }) })
  })
}
function install(previewId: string) {
  return run(async () => {
    await pluginClient.installPlugin({ previewId, acceptSourceChange: accepted.value }, { signal })
    tab.value = 'Installed'
    emit('installed')
    toast.success('Installed disabled. Review permissions in Manage capabilities.')
  })
}
</script>
<template>
  <div class="space-y-4 text-sm">
    <fieldset
      :disabled="busy"
      class="min-w-0 space-y-4"
    >
      <SegmentedControl
        v-model="tab"
        :options="tabs"
      />
      <template v-if="tab === 'Marketplace'">
        <p v-if="!discovery">
          Public discovery is disabled by the operator.
        </p>
        <template v-else>
          <p>
            GitHub authors apply the wormation-plugin topic themselves. Review each publisher and release before
            installing.
          </p>
          <form
            class="flex gap-2"
            @submit.prevent="search(0)"
          >
            <Input
              v-model="query"
              aria-label="Search public plugins"
              placeholder="Search public plugins"
              maxlength="100"
            />
            <Button>Search GitHub</Button>
          </form>
          <template v-if="results && !remote">
            <p v-if="results.partial">
              GitHub returned partial results. Narrow your search.
            </p>
            <p v-if="!results.repositories.length">
              No matching repositories.
            </p>
            <div
              v-for="repo in results.repositories"
              :key="repo.name"
              class="flex items-center justify-between gap-3 border-b pb-3"
            >
              <div>
                <a
                  class="font-semibold underline"
                  :href="`https://github.com/${repo.name}`"
                  target="_blank"
                  rel="noopener noreferrer"
                >{{ repo.name }}</a>
                · {{ repo.installed ? 'Installed' : 'Not installed' }}
                <p>{{ repo.description }}</p>
              </div>
              <Button
                variant="outline"
                @click="versions({ case: 'github', value: repo })"
              >
                Versions
              </Button>
            </div>
            <Button
              v-if="searchPage"
              variant="outline"
              @click="search(searchPage - 1)"
            >
              Previous results
            </Button>
            <Button
              v-if="results.more"
              variant="outline"
              @click="search(searchPage + 1)"
            >
              Next results
            </Button>
          </template>
        </template>
      </template>
      <template v-if="tab === 'Private sources' && !remote">
        <form
          v-if="form"
          class="grid max-w-xl gap-3"
          @submit.prevent="save(form)"
        >
          <label>Name<Input
            v-model="form.name"
            required
            :disabled="!!form.id"
          /></label>
          <label>HTTPS clone URL<Input
            v-model="form.repository"
            required
            :disabled="!!form.id"
          /></label>
          <label>Expected package ID<Input
            v-model="form.package"
            required
            :disabled="!!form.id"
          /></label>
          <label>Read-only HTTP Basic credential
            <select
              v-model="form.credentialId"
              class="block w-full rounded-md border bg-background p-2"
            >
              <option value="">Anonymous</option>
              <option
                v-for="c in credentials"
                :key="c.id"
                :value="c.id"
              >{{ c.name }}</option>
            </select>
          </label>
          <div class="flex gap-2">
            <Button
              type="button"
              variant="outline"
              @click="
                run(async () => {
                  if (form) {
                    await fetchJob({ case: 'test', value: form })
                    toast.success('Access verified')
                  }
                })
              "
            >
              Test access
            </Button>
            <Button type="submit">
              Save source
            </Button>
            <Button
              type="button"
              variant="ghost"
              @click="reset"
            >
              Cancel
            </Button>
          </div>
        </form>
        <template v-else>
          <Button @click="edit()">
            Add Git source
          </Button>
          <div
            v-for="s in sources"
            :key="s.id"
            class="space-y-2 border-b pb-3"
          >
            <p class="break-all">
              <strong>{{ s.name }}</strong> · {{ s.package }} · {{ s.repository }}
            </p>
            <div class="flex flex-wrap gap-2">
              <Button
                variant="outline"
                @click="versions({ case: 'sourceId', value: s.id })"
              >
                Refresh versions
              </Button>
              <Button
                variant="outline"
                @click="edit(s)"
              >
                Rotate credential
              </Button>
              <Button
                variant="ghost"
                @click="remove(s)"
              >
                Remove source
              </Button>
            </div>
          </div>
        </template>
      </template>
      <template v-if="remote && !review">
        <div class="flex flex-wrap items-center gap-3">
          <Button
            variant="ghost"
            @click="reset"
          >
            Back
          </Button>
          <strong>{{
            remote.case === 'github' ? remote.value.name : sources.find((s) => s.id === remote?.value)?.name
          }}</strong>
          <label><input
            v-model="prerelease"
            type="checkbox"
            @change="versions(remote)"
          > Include prereleases</label>
          <Button
            variant="outline"
            @click="versions(remote)"
          >
            Refresh versions
          </Button>
        </div>
        <template v-if="listing">
          <p
            v-for="warning in listing.data.warnings"
            :key="warning"
          >
            {{ warning }}
          </p>
          <p v-if="!listing.data.releases.length">
            No eligible tags. Publish a v&lt;SemVer&gt; release or tagged bundle.
          </p>
          <div
            v-for="(r, i) in listing.data.releases"
            :key="r.tag"
            class="flex items-center justify-between border-b pb-2"
          >
            <span>{{ r.package }} {{ r.tag }}
              {{
                r.prerelease
                  ? '· Prerelease'
                  : page === 0 && i === listing.data.releases.findIndex((v) => !v.prerelease)
                    ? '· Recommended'
                    : ''
              }}</span>
            <Button
              variant="outline"
              @click="inspect(listing.id, i)"
            >
              Preview
            </Button>
          </div>
          <Button
            v-if="page"
            @click="versions(remote, page - 1)"
          >
            Previous versions
          </Button>
          <Button
            v-if="listing.data.more"
            @click="versions(remote, page + 1)"
          >
            Next versions
          </Button>
        </template>
      </template>
      <div
        v-if="review && preview && preview.origin"
        class="space-y-3 break-all rounded-lg border p-4"
      >
        <h2 class="text-lg font-semibold">
          {{ preview.package }} {{ preview.version }}
        </h2>
        <p>
          {{ preview.origin.repository }} · {{ preview.origin.tag }} ·
          {{ preview.origin.signed ? 'Verified signature' : 'Unsigned' }}
        </p>
        <p>
          Commit: {{ preview.origin.commit }}<br>Bundle SHA-256: {{ preview.origin.bundleDigest }}<br>Component
          SHA-256: {{ preview.digest }}
        </p>
        <p>
          Exports: {{ preview.kinds.join(', ') }}<br>Hosts: {{ preview.requestedHosts.join(', ') || 'None' }} ·
          Credential: {{ preview.requestsCredential ? 'Requested' : 'None' }}
        </p>
        <details
          v-for="v in previous"
          :key="v.version"
        >
          <summary>
            Compare with {{ v.version }} · {{ v.digest === preview.digest ? 'Same component' : 'Changed component' }}
          </summary>
          {{ v.origin?.repository || 'Manual upload' }} · {{ v.kinds.join(', ') }} · Hosts:
          {{ v.requestedHosts.join(', ') || 'None' }} · Credential: {{ v.requestsCredential ? 'Requested' : 'None' }}
        </details>
        <label v-if="review.data.sourceChange"><input
          v-model="accepted"
          type="checkbox"
        > I accept that this package comes from a different
          repository.</label>
        <p>Preview expires {{ new Date(review.data.expiresAt).toLocaleString() }}. New versions start disabled.</p>
        <div class="flex gap-2">
          <Button
            :disabled="review.data.sourceChange && !accepted"
            @click="install(review.id)"
          >
            Install version
          </Button>
          <Button
            variant="outline"
            @click="review = undefined"
          >
            Cancel
          </Button>
        </div>
      </div>
    </fieldset>
    <p
      v-if="busy"
      role="status"
    >
      Working…
    </p>
    <p
      v-if="error"
      role="alert"
      class="text-destructive"
    >
      {{ error }}
    </p>
  </div>
</template>
