<script setup lang="ts">
import { Boxes, ChevronRight, Globe, KeyRound, PackageOpen, RefreshCw, ShieldCheck, SlidersHorizontal, Trash2, Upload } from '@lucide/vue'
import { computed, onMounted, ref } from 'vue'
import { toast } from 'vue-sonner'

import { errorMessage, pluginClient } from '@/api/client'
import NodeIcon from '@/components/NodeIcon.vue'
import PluginStatus from '@/components/PluginStatus.vue'
import PluginProgress from '@/components/PluginProgress.vue'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { useConfirm } from '@/composables/useConfirm'
import type { PluginVersion } from '@/gen/wormation/v1/plugin_pb'
import { useFlowStore } from '@/stores/flows'
import PluginMarketplace from '@/components/PluginMarketplace.vue'

const confirm = useConfirm()
const flowStore = useFlowStore()
const plugins = ref<PluginVersion[]>([])
const loading = ref(true)
const marketplace = ref<InstanceType<typeof PluginMarketplace>>()
const tab = ref('Installed')
const fileInput = ref<HTMLInputElement>()
const busy = ref(false)
const uploadProgress = ref<{ name: string; stage: 'Read file' | 'Upload' }>()
const editing = ref<PluginVersion>()
const justInstalled = ref(false)
const editOpen = ref(false)
const hosts = ref<string[]>([])
const credential = ref(false)
const approvedTypes = ref<string[]>([])
const newHost = ref('')
function approvedOrigin(origin: string) {
  // An empty origin means each credential supplies one on an approved host.
  if (origin) return hosts.value.some(host => origin === `https://${host}`)
  return hosts.value.length > 0 || Boolean(editing.value?.hostsFromCredentials)
}
const hostChoices = computed(() => {
  const plugin = editing.value
  return plugin ? [...new Set([...plugin.requestedHosts, ...hosts.value])] : []
})
function addHost() {
  let host = newHost.value.trim().toLowerCase()
  if (host.includes('://')) {
    try {
      host = new URL(host).host
    } catch {
      // The server rejects invalid names with a specific message.
    }
  }
  host = host.replace(/\/.*$/, '').replace(/\.$/, '')
  if (host && !hosts.value.includes(host)) hosts.value.push(host)
  newHost.value = ''
}
const error = ref('')

const installed = computed(() => plugins.value.map(plugin => {
  const prefix = `tenantpkg.${plugin.package}.`
  const suffix = `@${plugin.version}:${plugin.digest}`
  const nodes = plugin.kinds.map(kind => ({
    kind,
    id: kind.startsWith(prefix) && kind.endsWith(suffix)
      ? kind.slice(prefix.length, -suffix.length) : kind,
    descriptor: plugin.enabled ? flowStore.typeMap.get(kind) : undefined,
  }))
  return { plugin, nodes }
}))

async function load() {
  try {
    plugins.value = (await pluginClient.listPlugins({})).plugins
    if (plugins.value.some(plugin => plugin.enabled)) {
      // The installed IDs remain useful even if the editor catalog is unavailable.
      void flowStore.loadNodeTypes().catch(() => undefined)
    }
  } catch (failure) {
    error.value = errorMessage(failure)
  } finally {
    loading.value = false
  }
}

onMounted(load)

async function perform(action: () => Promise<unknown>) {
  busy.value = true
  error.value = ''
  try {
    await action()
    flowStore.descriptors = []
    await load()
  } catch (failure) {
    error.value = errorMessage(failure)
  } finally {
    busy.value = false
  }
}

async function upload() {
  const input = fileInput.value
  const file = input?.files?.[0]
  if (!input || !file) return
  input.value = ''
  uploadProgress.value = { name: file.name, stage: 'Read file' }
  await perform(async () => {
    if (file.size > 33 * 1024 * 1024) throw new Error('Plugin package exceeds 33 MiB')
    const data: unknown = JSON.parse(await file.text())
    if (!data || typeof data !== 'object' || !('component' in data) || typeof data.component !== 'string'
      || !('manifest' in data) || !data.manifest || typeof data.manifest !== 'object') {
      throw new Error('Expected a .wormation-plugin package with a manifest and a base64 component')
    }
    const component = Uint8Array.from(atob(data.component), (byte) => byte.charCodeAt(0))
    uploadProgress.value = { name: file.name, stage: 'Upload' }
    const { plugin } = await pluginClient.uploadPlugin({ manifestJson: JSON.stringify(data.manifest), component })
    tab.value = 'Installed'
    promptActivation(plugin)
  })
  uploadProgress.value = undefined
}

function promptActivation(plugin: PluginVersion | undefined) {
  if (plugin && !plugin.enabled) open(plugin, true)
  else toast.success('Plugin installed.')
}

function open(plugin: PluginVersion, afterInstall = false) {
  justInstalled.value = afterInstall
  editing.value = plugin
  hosts.value = [...plugin.approvedHosts]
  newHost.value = ''
  credential.value = plugin.allowCredential
  approvedTypes.value = [...plugin.approvedTypes]
  editOpen.value = true
}

async function activate(enabled: boolean) {
  const plugin = editing.value
  if (!plugin) return
  await perform(async () => {
    await pluginClient.setPluginActivation({
      package: plugin.package, version: plugin.version, enabled,
      hosts: enabled ? hosts.value : [], allowCredential: enabled && credential.value,
      approvedTypes: enabled ? plugin.credentialRequests
        .filter(request => approvedTypes.value.includes(request.id) && approvedOrigin(request.origin))
        .map(request => request.id) : [],
    })
    editOpen.value = false
    if (justInstalled.value) toast.success(`${plugin.package} enabled. Its nodes are available in the palette.`)
  })
}

async function remove(plugin: PluginVersion) {
  const ok = await confirm({
    title: 'Remove plugin version',
    message: `Remove ${plugin.package} ${plugin.version}? Drafts and run snapshots retain their pinned version.`,
    confirmLabel: 'Remove',
    destructive: true,
  })
  if (ok) await perform(() => pluginClient.deletePlugin({ package: plugin.package, version: plugin.version }))
}
</script>

<template>
  <section class="space-y-4 p-5">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h1 class="text-2xl font-semibold">
          Plugins
        </h1>
        <p class="text-sm text-muted-foreground">
          Install versioned WASM nodes for this tenant.
        </p>
      </div>
      <input
        ref="fileInput"
        type="file"
        accept=".wormation-plugin,.rmplugin,application/json"
        hidden
        @change="upload"
      >
      <Button
        :disabled="busy"
        @click="fileInput?.click()"
      >
        <Upload /> Upload package
      </Button>
    </div>
    <p
      v-if="error"
      role="alert"
      class="rounded-md border border-destructive/30 p-3 text-sm text-destructive"
    >
      {{ error }}
    </p>
    <PluginProgress
      v-if="uploadProgress"
      v-bind="uploadProgress"
    />
    <PluginMarketplace
      ref="marketplace"
      v-model="tab"
      :installed="plugins"
      @installed="promptActivation($event); flowStore.descriptors = []; load()"
    />
    <div
      v-if="tab === 'Installed' && !loading && !plugins.length && !error"
      class="rounded-xl border border-dashed px-5 py-10 text-center"
    >
      <PackageOpen class="mx-auto mb-3 size-8 text-muted-foreground" />
      <h2 class="font-semibold">
        No plugins installed
      </h2>
      <p class="mt-1 text-sm text-muted-foreground">
        Browse the marketplace or upload a package to add nodes to this tenant.
      </p>
      <Button
        class="mt-4"
        variant="outline"
        @click="tab = 'Marketplace'"
      >
        Browse marketplace
      </Button>
    </div>
    <ul
      v-if="tab === 'Installed' && plugins.length"
      class="divide-y overflow-hidden rounded-xl border bg-card text-card-foreground shadow-sm"
    >
      <li
        v-for="{ plugin, nodes } in installed"
        :key="`${plugin.package}@${plugin.version}`"
        class="min-w-0 p-4 sm:p-5"
      >
        <div class="flex flex-wrap items-center justify-between gap-4">
          <div class="flex min-w-0 flex-1 basis-72 items-start gap-3">
            <div class="grid size-10 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary">
              <NodeIcon
                :name="plugin.icon || 'package'"
                :glyph="plugin.customIcon"
                class="size-5"
              />
            </div>
            <div class="min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="font-semibold [overflow-wrap:anywhere]">
                  {{ plugin.package }}
                </h2>
                <span class="rounded bg-muted px-1.5 py-0.5 font-mono text-xs text-muted-foreground [overflow-wrap:anywhere]">v{{ plugin.version }}</span>
                <PluginStatus :state="plugin.enabled ? 'Enabled' : 'Disabled'" />
              </div>
              <p class="text-sm text-muted-foreground [overflow-wrap:anywhere]">
                <span v-if="plugin.origin?.instanceName">{{ plugin.origin.instanceName }} · </span>
                {{ plugin.origin?.repository || 'Uploaded package' }}
              </p>
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            <Button
              size="sm"
              variant="outline"
              :disabled="busy"
              @click="open(plugin)"
            >
              <SlidersHorizontal /> Manage capabilities
            </Button>
            <Button
              v-if="plugin.origin"
              size="icon-sm"
              variant="ghost"
              title="Check for updates"
              :aria-label="`Check for updates for ${plugin.package} ${plugin.version}`"
              :disabled="busy"
              @click="marketplace?.updates(plugin.origin)"
            >
              <RefreshCw />
            </Button>
            <Button
              v-if="!plugin.enabled"
              size="icon-sm"
              variant="ghost"
              title="Remove version"
              :aria-label="`Remove ${plugin.package} ${plugin.version}`"
              class="text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
              :disabled="busy"
              @click="remove(plugin)"
            >
              <Trash2 />
            </Button>
          </div>
        </div>
        <div class="mt-3 flex flex-wrap items-baseline gap-x-3 gap-y-2 text-xs sm:ml-[3.25rem]">
          <span class="inline-flex items-center gap-1.5 font-medium text-muted-foreground">
            <Boxes class="size-4" />{{ nodes.length === 1 ? 'Node' : `Nodes (${nodes.length})` }}
          </span>
          <ul
            class="min-w-0 flex-1 basis-52 space-y-2"
            aria-label="Exported nodes"
          >
            <li
              v-for="node in nodes"
              :key="node.kind"
              class="[overflow-wrap:anywhere]"
            >
              <div class="flex flex-wrap items-center gap-2">
                <span
                  v-if="node.descriptor?.category"
                  class="text-muted-foreground"
                >Palette → {{ node.descriptor.category }} →</span>
                <span
                  v-if="node.descriptor"
                  class="text-sm font-medium"
                >{{ node.descriptor.displayName }}</span>
                <code class="select-all rounded bg-muted px-1.5 py-0.5">{{ node.id }}</code>
              </div>
              <p
                v-if="node.descriptor?.description"
                class="mt-1 text-muted-foreground"
              >
                {{ node.descriptor.description }}
              </p>
            </li>
          </ul>
        </div>
        <p
          v-if="!plugin.enabled"
          class="mt-2 text-xs text-muted-foreground sm:ml-[3.25rem]"
        >
          Hidden from the node palette. Choose <strong>Manage capabilities → Enable</strong> to add this version.
        </p>
        <div class="mt-3 flex flex-wrap items-center gap-x-5 gap-y-2 text-xs text-muted-foreground sm:ml-[3.25rem]">
          <span class="inline-flex items-center gap-1.5"><Globe class="size-4" />{{ plugin.hostsFromCredentials && !plugin.approvedHosts.length ? 'Hosts from credentials' : plugin.tenantHosts ? `Approved hosts: ${plugin.approvedHosts.length}` : plugin.requestedHosts.length ? `Approved hosts: ${plugin.approvedHosts.length}/${plugin.requestedHosts.length}` : 'No network access' }}</span>
          <span
            v-if="plugin.requestsCredential"
            class="inline-flex items-center gap-1.5"
          ><KeyRound class="size-4" />{{ plugin.allowCredential ? 'Credential approved' : 'Credential not approved' }}</span>
          <span
            v-if="plugin.origin?.signed"
            class="inline-flex items-center gap-1.5"
          ><ShieldCheck class="size-4" />Verified signature</span>
        </div>
        <details class="group mt-3 text-xs sm:ml-[3.25rem]">
          <summary class="flex w-fit cursor-pointer list-none items-center gap-1 rounded font-medium text-muted-foreground hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
            <ChevronRight class="size-3.5 group-open:rotate-90" /> Package details
          </summary>
          <dl class="mt-2 grid min-w-0 gap-x-4 gap-y-2 rounded-lg bg-muted/50 p-3 [overflow-wrap:anywhere] sm:grid-cols-[auto_minmax(0,1fr)] [&_dt]:font-medium [&_dt]:text-muted-foreground">
            <dt>Full node IDs</dt>
            <dd>
              <code
                v-for="kind in plugin.kinds"
                :key="kind"
                class="block select-all"
              >{{ kind }}</code>
            </dd>
            <dt>Component SHA-256</dt><dd class="select-all font-mono">
              {{ plugin.digest }}
            </dd>
            <template v-if="plugin.origin">
              <template v-if="plugin.origin.instanceName">
                <dt>Marketplace</dt><dd>{{ plugin.origin.instanceName }} · {{ plugin.origin.transport }} · {{ plugin.origin.baseUrl }}</dd>
              </template>
              <dt>Source tag</dt><dd>{{ plugin.origin.tag }}</dd>
              <dt>Signature</dt><dd>{{ plugin.origin.signed ? 'Verified' : 'Unsigned' }}</dd>
              <dt>Commit</dt><dd class="select-all font-mono">
                {{ plugin.origin.commit }}
              </dd>
              <dt>Bundle SHA-256</dt><dd class="select-all font-mono">
                {{ plugin.origin.bundleDigest }}
              </dd>
            </template>
          </dl>
        </details>
      </li>
    </ul>
    <Dialog v-model:open="editOpen">
      <DialogContent
        v-if="editing"
        class="max-h-[90vh] overflow-y-auto"
      >
        <DialogHeader>
          <DialogTitle>
            {{ justInstalled ? `Enable ${editing.package} ${editing.version}?` : `${editing.package} ${editing.version}` }}
          </DialogTitle>
          <DialogDescription v-if="justInstalled">
            Installation complete. Enable this version to show its nodes in the palette, or choose Not now and enable it later under Manage capabilities.
          </DialogDescription>
          <DialogDescription v-else>
            Approve only the capabilities this version needs.
          </DialogDescription>
        </DialogHeader>
        <p
          v-if="justInstalled && (editing.requestedHosts.length || editing.tenantHosts || editing.requestsCredential)"
          class="text-sm text-muted-foreground"
        >
          Permissions are optional. Select only the access you want to grant.
        </p>
        <fieldset
          v-if="editing.requestedHosts.length || editing.tenantHosts"
          class="space-y-2"
        >
          <legend class="text-sm font-semibold">
            HTTP hosts
          </legend>
          <p
            v-if="editing.tenantHosts"
            class="text-sm text-muted-foreground"
          >
            This plugin works with your own services. Add the exact host names it may call, such as
            <code>shop.example.com</code>. Private networks stay blocked.
          </p>
          <label
            v-for="host in hostChoices"
            :key="host"
            class="flex items-center gap-2 text-sm"
          >
            <input
              v-model="hosts"
              type="checkbox"
              :value="host"
            >
            {{ host }}
            <span
              v-if="!editing.requestedHosts.includes(host)"
              class="text-xs text-muted-foreground"
            >added by you</span>
          </label>
          <form
            v-if="editing.tenantHosts"
            class="flex gap-2"
            @submit.prevent="addHost"
          >
            <input
              v-model="newHost"
              aria-label="Host name to approve"
              placeholder="shop.example.com"
              class="h-8 min-w-0 flex-1 rounded-md border bg-background px-2 text-sm"
            >
            <Button
              type="submit"
              size="sm"
              variant="outline"
              :disabled="!newHost.trim() || hostChoices.length >= 32"
            >
              Add host
            </Button>
          </form>
        </fieldset>
        <label
          v-if="editing.requestsCredential"
          class="flex items-center gap-2 text-sm"
        >
          <input
            v-model="credential"
            type="checkbox"
          >
          Allow a configured HTTP credential on its exact origin
        </label>
        <fieldset
          v-if="editing.credentialRequests.length"
          class="space-y-3 text-sm"
        >
          <legend class="font-semibold">
            Plugin credentials
          </legend>
          <p>{{ editing.hostsFromCredentials ? 'Each credential sets its own Service URL.' : 'Approve the host first.' }} Each version needs its own credentials.</p>
          <label
            v-for="request in editing.credentialRequests"
            :key="request.id"
            class="flex items-start gap-2 rounded-md border p-3"
          >
            <input
              v-model="approvedTypes"
              type="checkbox"
              :value="request.id"
              :disabled="!approvedOrigin(request.origin)"
            >
            <span class="min-w-0 break-words">
              <strong>{{ request.label }}</strong> · {{ request.strategy }}<br>
              {{ request.origin || (editing.hostsFromCredentials
                ? 'Service URL entered per credential: any public HTTPS URL, which the plugin may call when that credential is selected'
                : 'Service URL entered per credential, on an approved host') }}<br>
              {{ request.fields.join(', ') }}<br>
              {{ request.bindings.join('; ') }}<br>
              {{ request.testPath ? `Test: GET ${request.testPath}` : 'No connection test' }}
            </span>
          </label>
        </fieldset>
        <p
          v-if="error"
          role="alert"
          class="text-sm text-destructive"
        >
          {{ error }}
        </p>
        <DialogFooter>
          <Button
            v-if="justInstalled"
            variant="outline"
            :disabled="busy"
            @click="editOpen = false"
          >
            Not now
          </Button>
          <Button
            v-if="editing.enabled"
            variant="outline"
            :disabled="busy"
            @click="activate(false)"
          >
            Disable
          </Button>
          <Button
            :disabled="busy"
            @click="activate(true)"
          >
            {{ editing.enabled ? 'Save capabilities' : 'Enable' }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </section>
</template>
