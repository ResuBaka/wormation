<script setup lang="ts">
import { create } from '@bufbuild/protobuf'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { errorMessage, teamClient } from '@/api/client'
import LoginPolicy from '@/components/LoginPolicy.vue'
import SimpleSelect from '@/components/SimpleSelect.vue'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useConfirm } from '@/composables/useConfirm'
import {
  AuthenticationAction as Action,
  OidcRuleSchema,
  OidcSettingsSchema,
  type GetAuthenticationResponse,
  type InstallationTenant,
} from '@/gen/wormation/v1/team_pb'
import { useAuthStore } from '@/stores/auth'

const auth = useAuthStore()
const confirm = useConfirm()
const settings = ref<GetAuthenticationResponse>()
const tenants = ref<InstallationTenant[]>([])
const draft = ref(create(OidcSettingsSchema))
const secret = ref('')
const error = ref('')
const busy = ref(false)
const editing = ref(false)
const roles = ['viewer', 'operator', 'editor', 'admin'].map((value) => ({ value, label: value }))
const target = computed(() => tenants.value.find((t) => t.id === settings.value?.active?.tenantId))
const draftName = computed(() => tenants.value.find((t) => t.id === draft.value.tenantId)?.name)
const copied = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined
async function load() {
  clearTimeout(timer)
  error.value = ''
  try {
    const [state, directory] = await Promise.all([
      teamClient.getAuthentication({}),
      teamClient.listInstallationTenants({}),
    ])
    tenants.value = directory.tenants
    settings.value = state
    editing.value = false
    secret.value = ''
    if (state.result === 'Waiting for sign-in') timer = setTimeout(load, 2000)
  } catch (e) {
    error.value = errorMessage(e)
  }
}
onMounted(load)
onUnmounted(() => clearTimeout(timer))
function edit() {
  clearTimeout(timer)
  const s = settings.value
  const source = s?.draft ?? s?.active
  draft.value = create(
    OidcSettingsSchema,
    source
      ? {
          ...source,
          rules: source.rules.map((r) => create(OidcRuleSchema, { group: r.group, role: r.role })),
          secretConfigured: source.secretConfigured && (!!s?.draft || s?.source !== 'deployment'),
        }
      : {
          tenantId: auth.user?.tenantId,
          label: 'Single sign-on',
          scopes: 'profile email',
          groupClaim: 'groups',
        },
  )
  secret.value = ''
  editing.value = true
}
async function apply(action: Action) {
  const s = settings.value
  if (!s || busy.value) return
  if (
    action === Action.ACTIVATE &&
    !(await confirm({
      title: 'Activate single sign-on?',
      message: `Replace the live provider for this installation with ${s.draft?.issuer} targeting ${tenants.value.find((t) => t.id === s.draft?.tenantId)?.name}. Existing sessions stay signed in.`,
      confirmLabel: 'Activate',
    }))
  )
    return
  if (
    action === Action.DISABLE &&
    !(await confirm({
      title: 'Disable single sign-on?',
      message: 'Remove the active provider and any draft. Deployment settings will not take over.',
      confirmLabel: 'Disable',
      destructive: true,
    }))
  )
    return
  const tab = action === Action.TEST ? window.open('about:blank', '_blank') : null
  if (action === Action.TEST && !tab) {
    error.value = 'Allow pop-ups to test sign-in.'
    return
  }
  if (tab) tab.opener = null
  busy.value = true
  error.value = ''
  try {
    const response = await teamClient.configureAuthentication({
      action,
      version: s.version,
      draft: action === Action.SAVE ? draft.value : undefined,
      secret: action === Action.SAVE && draft.value.confidential ? secret.value : '',
    })
    if (tab) tab.location.replace(response.authorizationUrl)
    await load()
  } catch (e) {
    tab?.close()
    error.value = errorMessage(e)
  } finally {
    busy.value = false
  }
}
async function copy() {
  if (!settings.value) return
  try {
    await navigator.clipboard.writeText(settings.value.callback)
    copied.value = true
  } catch {
    error.value = 'Select the redirect URI and copy it manually.'
  }
}
</script>
<template>
  <div class="box-content max-w-3xl space-y-6 p-5 text-sm">
    <header class="flex items-start justify-between gap-3">
      <div>
        <h2 class="text-lg font-semibold">
          Authentication
        </h2>
        <p class="text-muted-foreground">
          One OpenID Connect provider can sign users in to one tenant.
        </p>
      </div>
      <Button
        variant="ghost"
        :disabled="busy"
        @click="load"
      >
        Reload
      </Button>
    </header>
    <p
      v-if="error"
      class="text-destructive"
      role="alert"
    >
      {{ error }}
    </p>
    <template v-if="settings">
      <section class="grid gap-3">
        <h3 class="font-semibold">
          Live sign-in · {{ settings.source }}
        </h3>
        <p
          v-if="settings.active"
          class="break-all"
        >
          {{ settings.active.label }} · {{ settings.active.issuer }} → {{ target?.name }} ·
          {{ settings.requireSso ? 'SSO required' : 'Passwords allowed' }}
        </p>
        <div class="flex flex-wrap gap-2">
          <Button
            v-if="!editing"
            :disabled="busy"
            @click="edit"
          >
            {{
              settings.draft
                ? 'Edit draft'
                : settings.source === 'deployment'
                  ? 'Take over'
                  : settings.active
                    ? 'Edit as draft'
                    : 'Set up single sign-on'
            }}
          </Button>
          <Button
            v-if="settings.active"
            variant="outline"
            :disabled="busy || settings.requireSso"
            @click="apply(Action.DISABLE)"
          >
            Disable
          </Button>
        </div>
        <div
          v-if="settings.callback"
          class="flex items-end gap-2"
        >
          <label class="grow">Redirect URI<Input
            readonly
            :model-value="settings.callback"
          /></label>
          <Button
            variant="outline"
            @click="copy"
          >
            {{ copied ? 'Copied' : 'Copy' }}
          </Button>
        </div>
        <p v-else>
          Set WORMATION_PUBLIC_BASE_URL to an HTTPS URL on every server before testing.
        </p>
      </section>
      <form
        v-if="editing"
        class="grid gap-4 border-t pt-4"
        @submit.prevent="apply(Action.SAVE)"
      >
        <h3 class="font-semibold">
          Unpublished configuration
        </h3>
        <label>Target tenant<SimpleSelect
          :model-value="draft.tenantId"
          :options="tenants.map((t) => ({ label: t.name, value: t.id }))"
          @update:model-value="draft.tenantId = $event ?? ''"
        /></label>
        <label>Issuer URL<Input
          v-model="draft.issuer"
          required
          type="url"
          placeholder="https://id.example.com"
        /></label>
        <label>Client ID<Input
          v-model="draft.clientId"
          required
        /></label>
        <label class="flex items-center gap-2"><input
          v-model="draft.confidential"
          type="checkbox"
          @change="secret = ''"
        >Confidential
          client</label>
        <template v-if="draft.confidential">
          <label>Client secret<Input
            v-model="secret"
            type="password"
            autocomplete="new-password"
            :required="!draft.secretConfigured"
            :placeholder="
              draft.secretConfigured ? 'Leave blank to keep the current secret' : 'Enter a new secret'
            "
          /></label>
          <p v-if="!settings.keyAvailable">
            Configure WORMATION_OIDC_KEY_FILE on every server for confidential clients.
          </p>
        </template>
        <p v-else>
          Public client · no client secret will be stored in this draft.
        </p>
        <label>Button label<Input v-model="draft.label" /></label>
        <div class="grid gap-3 sm:grid-cols-2">
          <label>Extra scopes (openid is included)<Input v-model="draft.scopes" /></label>
          <label>Group claim<Input v-model="draft.groupClaim" /></label>
        </div>
        <p>
          Without rules, users receive viewer access. Otherwise a matching group is required and the highest
          matching role wins. Owners keep their role.
        </p>
        <div
          v-for="(rule, i) in draft.rules"
          :key="i"
          class="flex gap-2"
        >
          <Input
            v-model="rule.group"
            aria-label="Group"
            required
          />
          <SimpleSelect
            aria-label="Role"
            :model-value="rule.role"
            :options="roles"
            @update:model-value="rule.role = $event ?? 'viewer'"
          />
          <Button
            type="button"
            variant="ghost"
            @click="draft.rules.splice(i, 1)"
          >
            Remove
          </Button>
        </div>
        <div class="flex flex-wrap gap-2">
          <Button
            type="button"
            variant="outline"
            class="mr-auto"
            @click="draft.rules.push(create(OidcRuleSchema, { role: 'viewer' }))"
          >
            Add group
          </Button>
          <Button
            type="button"
            variant="ghost"
            @click="load"
          >
            Cancel
          </Button>
          <Button
            type="submit"
            :disabled="busy || !draftName || (draft.confidential && !settings.keyAvailable)"
          >
            Save draft
          </Button>
        </div>
      </form>
      <section
        v-else-if="settings.draft"
        class="grid gap-3 border-t pt-4"
      >
        <h3 class="font-semibold">
          Unpublished draft · {{ tenants.find((t) => t.id === settings?.draft?.tenantId)?.name }}
        </h3>
        <p class="break-all">
          {{ settings.draft.issuer }} · {{ settings.draft.clientId }}
        </p>
        <p role="status">
          {{ settings.result || 'Test the draft in a new tab before activating it.' }}
        </p>
        <div class="flex flex-wrap gap-2">
          <Button
            variant="outline"
            :disabled="busy || !settings.callback"
            @click="apply(Action.TEST)"
          >
            Test sign-in
          </Button>
          <Button
            :disabled="busy || !settings.tested"
            @click="apply(Action.ACTIVATE)"
          >
            Activate
          </Button>
          <Button
            variant="ghost"
            :disabled="busy"
            @click="apply(Action.DISCARD)"
          >
            Discard draft
          </Button>
        </div>
      </section>
      <div class="border-t pt-4">
        <LoginPolicy
          v-if="target?.id === auth.user?.tenantId && auth.user?.role === 'owner'"
          :key="settings.version"
          installation
          @changed="load"
        />
        <p v-else-if="target">
          Ask an owner of {{ target.name }} to change the sign-in policy in Team.
          <RouterLink
            class="underline"
            to="/admin/settings/tenants"
          >Switch tenant</RouterLink>
        </p>
      </div>
    </template>
  </div>
</template>
