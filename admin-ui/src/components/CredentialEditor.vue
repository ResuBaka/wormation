<script setup lang="ts">
import { Activity } from '@lucide/vue'
import { computed, onUnmounted, ref, watch } from 'vue'

import { credentialClient, errorMessage } from '@/api/client'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import type { Credential, CredentialType, SftpHostKeyApproval } from '@/gen/wormation/v1/credential_pb'
import { statusStyle } from '@/lib/status'

import SimpleSelect from './SimpleSelect.vue'

type HostKeyApproval = Pick<SftpHostKeyApproval, 'jobId' | 'fingerprint'>
type TestStatus =
  | { kind: 'running' | 'succeeded'; title: string }
  | { kind: 'failed'; title: string; detail: string }

const props = defineProps<{ credential?: Credential; allowedTypes?: readonly string[] }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ saved: [credential: Credential] }>()
const types = ref<CredentialType[]>([])
const name = ref('')
const typeId = ref<string>()
const values = ref<Record<string, string>>({})
const externalFields = ref<Record<string, string>>({})
const sources = ref<Record<string, 'sealed' | 'external'>>({})
const error = ref('')
const loading = ref(false)
const saving = ref(false)
const testStatus = ref<TestStatus>()
const hostKeyPrompt = ref<HostKeyApproval>()
let testController: AbortController | undefined
const fixedFields = new Set([
  'origin', 'baseUrl', 'authorizationUrl', 'tokenUrl', 'clientId', 'scope',
  'host', 'port', 'database', 'tls', 'bucket', 'fingerprint',
])
const mqttVersions = ['3.1', '3.1.1', '5.0'].map((version) => ({ value: version, label: version }))

const available = computed(() => types.value.filter((type) => !props.allowedTypes || props.allowedTypes.includes(type.type)))
const options = computed(() => available.value.map((type) => ({ value: type.type, label: type.displayName })))
const selected = computed(() => available.value.find((type) => type.type === typeId.value))
const replacingSecrets = computed(() => props.credential?.encryptionKeyMismatch ?? false)
const sourceOptions = [
  { value: 'sealed', label: 'Stored in Wormation' },
  { value: 'external', label: 'External secret alias' },
]
const editableFields = computed(() => selected.value?.fields.filter((field) => !replacingSecrets.value || field.secret))
const testing = computed(() => testStatus.value?.kind === 'running')
const testAppearance = computed(() => testStatus.value ? statusStyle(testStatus.value.kind) : undefined)
const showTestButton = computed(() => Boolean(selected.value?.testable && !replacingSecrets.value))
const requiresAuthBeforeTest = computed(() => !props.credential && typeId.value === 'oauth2AuthorizationCode')

function resetTest() {
  testController?.abort()
  testController = undefined
  testStatus.value = undefined
  hostKeyPrompt.value = undefined
}

onUnmounted(resetTest)

watch(open, async (visible, _, cleanup) => {
  resetTest()
  if (!visible) {
    values.value = {}
    return
  }
  const controller = new AbortController()
  cleanup(() => controller.abort())
  name.value = props.credential?.name ?? ''
  typeId.value = props.credential?.type
  values.value = { ...props.credential?.publicMeta }
  externalFields.value = { ...props.credential?.externalFields }
  sources.value = {}
  for (const field of Object.keys(externalFields.value)) sources.value[field] = 'external'
  error.value = ''
  loading.value = true
  try {
    const list = await credentialClient.listCredentialTypes({}, { signal: controller.signal })
    if (controller.signal.aborted) return
    types.value = list.types
    if (!typeId.value && available.value.length === 1) typeId.value = available.value[0]?.type
  } catch (err) {
    if (!controller.signal.aborted) error.value = errorMessage(err)
  } finally {
    if (!controller.signal.aborted) loading.value = false
  }
})

function chooseType(type: string | undefined) {
  resetTest()
  values.value = {}
  externalFields.value = {}
  sources.value = {}
  typeId.value = type
}

function changeSource(field: string, value?: string) {
  if (value !== 'sealed' && value !== 'external') return
  resetTest()
  sources.value[field] = value
  values.value[field] = ''
}

function setFieldValue(field: string, value: string) {
  if (values.value[field] !== value) resetTest()
  values.value[field] = value
}

function setExternalAlias(field: string, value: string) {
  if (externalFields.value[field] !== value) resetTest()
  externalFields.value[field] = value
}

function buildDraftPayload() {
  const fields = Object.fromEntries((editableFields.value ?? []).flatMap((field) => {
    if (props.credential && fixedFields.has(field.name)) return []
    if (sources.value[field.name] === 'external') return []
    const value = values.value[field.name]
    if (props.credential && field.name === 'protocolVersion'
      && (value ?? '3.1.1') === (props.credential.publicMeta[field.name] ?? '3.1.1')) return []
    return value === undefined ? [] : [[field.name, value]]
  }))
  const references = Object.fromEntries(Object.entries(externalFields.value)
    .filter(([field, alias]) => sources.value[field] === 'external' && alias !== props.credential?.externalFields[field]))
  return { fields, externalFields: references }
}

async function testConnection(approval?: HostKeyApproval) {
  if (!selected.value || !showTestButton.value || requiresAuthBeforeTest.value || saving.value) return
  resetTest()
  const request = new AbortController()
  testController = request
  const options = { signal: request.signal }
  testStatus.value = { kind: 'running', title: 'Starting connection test…' }
  try {
    let jobId: string
    if (approval && props.credential) {
      jobId = (await credentialClient.testCredential({
        id: props.credential.id,
        sftpHostKeyApproval: approval,
      }, options)).jobId
      if (request.signal.aborted) return
      values.value.fingerprint = approval.fingerprint
    } else {
      const payload = buildDraftPayload()
      jobId = (await credentialClient.testDraftCredential({
        type: selected.value.type,
        fields: payload.fields,
        externalFields: payload.externalFields,
        credentialId: props.credential?.id,
      }, options)).jobId
      if (request.signal.aborted) return
    }
    for await (const { job } of credentialClient.watchCredentialJob({ jobId }, {
      ...options,
      timeoutMs: 90_000,
    })) {
      if (request.signal.aborted) return
      if (!job) continue
      switch (job.status) {
        case 'succeeded':
          testStatus.value = { kind: 'succeeded', title: 'Connection test passed' }
          return
        case 'failed': {
          let detail = job.error
          if (job.sftpHostKeyFingerprint) {
            hostKeyPrompt.value = { jobId: job.id, fingerprint: job.sftpHostKeyFingerprint }
            detail = 'Verify the fingerprint with your SFTP server administrator before trusting this host key.'
          }
          testStatus.value = { kind: 'failed', title: 'Connection test failed', detail }
          return
        }
        default:
          testStatus.value = { kind: 'running', title: 'Waiting for the worker…' }
      }
    }
    throw new Error('The connection to the server closed before a result was received.')
  } catch (err) {
    if (!request.signal.aborted) {
      testStatus.value = { kind: 'failed', title: 'Connection test failed', detail: errorMessage(err) }
    }
  } finally {
    if (testController === request) testController = undefined
  }
}

function trustAndRetest() {
  const prompt = hostKeyPrompt.value
  if (!prompt) return
  if (props.credential) {
    void testConnection(prompt)
    return
  }
  values.value.fingerprint = prompt.fingerprint
  void testConnection()
}

async function submit() {
  if (!selected.value || saving.value) return
  resetTest()
  saving.value = true
  error.value = ''
  try {
    const draft = buildDraftPayload()
    const payload = { name: name.value.trim(), ...draft }
    const credential = props.credential
    const response = credential
      ? await credentialClient.updateCredential(replacingSecrets.value
        ? { id: credential.id, fields: draft.fields, replaceSecretsAt: credential.updatedAt }
        : { id: credential.id, ...payload })
      : await credentialClient.createCredential({ type: selected.value.type, ...payload })
    if (!response.credential) throw new Error('The server did not return the saved credential.')
    open.value = false
    emit('saved', response.credential)
  } catch (err) {
    error.value = errorMessage(err)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent>
      <DialogHeader>
        <DialogTitle>{{ replacingSecrets ? 'Re-enter credential secrets' : credential ? 'Edit credential' : 'New credential' }}</DialogTitle>
        <DialogDescription v-if="replacingSecrets">
          {{ credential?.name }} was saved under a different encryption key. If the original key is unavailable,
          replace the saved secrets here. Existing flow references and connection settings stay the same.
        </DialogDescription>
        <DialogDescription v-else>
          Secret values are write-only.
        </DialogDescription>
      </DialogHeader>
      <form
        class="grid max-h-[65vh] gap-3 overflow-y-auto pe-1"
        @submit.prevent="submit"
      >
        <Alert
          v-if="error"
          variant="destructive"
        >
          <AlertDescription>{{ error }}</AlertDescription>
        </Alert>
        <p
          v-if="replacingSecrets"
          class="text-sm text-muted-foreground"
        >
          All previous secrets will be replaced. Leave optional fields blank only if they are no longer needed.
          <template v-if="typeId === 'oauth2AuthorizationCode'">
            Authorize this credential again after saving.
          </template>
        </p>
        <label
          v-if="!replacingSecrets"
          class="grid gap-1 text-sm font-medium"
        >
          Name
          <Input
            v-model="name"
            required
            maxlength="200"
          />
        </label>
        <div
          v-if="!replacingSecrets"
          class="grid gap-1"
        >
          <label
            for="credential-editor-type"
            class="text-sm font-medium"
          >Type</label>
          <SimpleSelect
            id="credential-editor-type"
            :model-value="typeId"
            :options="options"
            :disabled="loading || !!credential"
            @update:model-value="chooseType"
          />
        </div>
        <div
          v-for="field in editableFields"
          :key="field.name"
          class="grid gap-1 text-sm font-medium"
        >
          <label :for="`credential-${field.name}`">{{ field.label }}</label>
          <SimpleSelect
            v-if="field.secret && selected?.supportsExternalFields && !replacingSecrets"
            :aria-label="`${field.label} source`"
            :model-value="sources[field.name] ?? 'sealed'"
            :options="sourceOptions"
            @update:model-value="changeSource(field.name, $event)"
          />
          <template v-if="sources[field.name] === 'external'">
            <Input
              :id="`credential-${field.name}`"
              :model-value="externalFields[field.name] ?? ''"
              :disabled="replacingSecrets"
              required
              autocomplete="off"
              placeholder="Alias configured by your deployment operator"
              maxlength="100"
              pattern="[A-Za-z0-9_\-]+"
              @update:model-value="setExternalAlias(field.name, String($event))"
            />
          </template>
          <SimpleSelect
            v-else-if="field.name === 'protocolVersion'"
            :id="`credential-${field.name}`"
            :model-value="values[field.name] ?? '3.1.1'"
            :options="mqttVersions"
            @update:model-value="setFieldValue(field.name, $event ?? '3.1.1')"
          />
          <Input
            v-else
            :id="`credential-${field.name}`"
            :model-value="values[field.name] ?? ''"
            :type="field.secret ? 'password' : 'text'"
            :autocomplete="field.secret ? 'new-password' : 'off'"
            :required="!!credential?.externalFields[field.name] || (field.required && (replacingSecrets || !credential || !field.secret))"
            :disabled="!!credential && fixedFields.has(field.name)"
            :placeholder="credential && field.secret && !replacingSecrets ? 'Leave blank to keep current value' : undefined"
            @update:model-value="setFieldValue(field.name, String($event))"
          />
          <span
            v-if="field.name === 'fingerprint' && !values[field.name]"
            class="text-xs font-normal text-muted-foreground"
          >
            {{ credential ? 'Run Test connection to verify and trust the server key.' : 'Leave blank to verify and trust the server key during a connection test.' }}
          </span>
          <span
            v-else-if="field.name === 'testPath'"
            class="text-xs font-normal text-muted-foreground"
          >
            Use a read-only endpoint that requires authentication, such as /api/v1/me. Leave blank to test /.
          </span>
          <span
            v-else-if="field.name === 'tls' && typeId === 'mqtt'"
            class="text-xs font-normal text-muted-foreground"
          >
            A blank value uses verified TLS, even on port 1883. For a plain TCP listener, set this to <code>disable</code> when creating the credential.
          </span>
        </div>
        <p
          v-if="requiresAuthBeforeTest"
          class="text-xs text-muted-foreground"
        >
          Save and authorize this credential before testing its connection.
        </p>
        <div
          v-if="testStatus && testAppearance"
          role="status"
          class="flex items-start gap-3 rounded-lg border border-current/20 p-3 text-sm"
          :class="testAppearance.badge"
        >
          <component
            :is="testAppearance.icon"
            aria-hidden="true"
            class="size-5 shrink-0"
            :class="[testAppearance.color, { 'motion-safe:animate-spin': testAppearance.spin }]"
          />
          <div class="min-w-0 flex-1 text-foreground">
            <p class="font-semibold">
              {{ testStatus.title }}
            </p>
            <p
              v-if="testStatus.kind === 'failed' && testStatus.detail"
              class="mt-1 wrap-anywhere"
            >
              {{ testStatus.detail }}
            </p>
            <dl
              v-if="hostKeyPrompt"
              class="mt-2 grid gap-1 rounded-md border bg-background/80 p-2.5 text-xs"
            >
              <dt class="font-medium">
                Host
              </dt>
              <dd class="break-all">
                {{ values.host }} (port {{ values.port || '22' }})
              </dd>
              <dt class="mt-1 font-medium">
                SHA256 fingerprint
              </dt>
              <dd class="font-mono break-all">
                {{ hostKeyPrompt.fingerprint }}
              </dd>
            </dl>
            <Button
              v-if="hostKeyPrompt"
              type="button"
              size="sm"
              class="mt-2"
              :disabled="testing || saving"
              @click="trustAndRetest"
            >
              {{ credential ? 'Trust host key and retest' : 'Use fingerprint and retest' }}
            </Button>
          </div>
        </div>
        <DialogFooter class="flex-wrap gap-2">
          <Button
            v-if="showTestButton"
            type="button"
            variant="outline"
            class="sm:me-auto"
            :disabled="!selected || loading || saving || testing || requiresAuthBeforeTest"
            @click="testConnection()"
          >
            <Activity aria-hidden="true" />
            {{ testing ? 'Testing…' : 'Test connection' }}
          </Button>
          <Button
            type="button"
            variant="ghost"
            :disabled="saving"
            @click="open = false"
          >
            Cancel
          </Button>
          <Button
            type="submit"
            :disabled="!selected || loading || saving"
          >
            {{ saving ? 'Saving…' : replacingSecrets ? 'Replace secrets' : 'Save credential' }}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>
</template>
