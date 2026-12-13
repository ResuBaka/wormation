<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { credentialClient, errorMessage } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import type { SecretManager } from '@/gen/wormation/v1/credential_pb'
import SimpleSelect from './SimpleSelect.vue'

const props = defineProps<{ manager?: SecretManager; usage?: string[] }>()
const emit = defineEmits<{ saved: [manager: SecretManager] }>()
const open = defineModel<boolean>('open', { required: true })
const name = ref('')
const provider = ref('openbao')
const origin = ref('')
const mount = ref('secret')
const authMount = ref('approle')
const method = ref('token')
const roleId = ref('')
const secret = ref('')
const path = ref('')
const key = ref('')
const feedback = ref('')
const busy = ref(false)
const draft = computed(() => ({
  manager: { id: props.manager?.id, revision: props.manager?.revision, name: name.value.trim(), provider: provider.value,
    origin: origin.value.trim(), mount: mount.value.trim(), authMount: method.value === 'token' ? '' : authMount.value.trim() },
  secret: secret.value, roleId: method.value === 'token' ? '' : roleId.value,
}))
watch(open, (active) => {
  secret.value = roleId.value = path.value = key.value = feedback.value = ''
  if (!active) return
  const m = props.manager
  name.value = m?.name ?? 'Production'
  provider.value = m?.provider ?? 'openbao'
  origin.value = m?.origin ?? ''
  mount.value = m?.mount ?? 'secret'
  authMount.value = m?.authMount || 'approle'
  method.value = m?.authMount ? 'approle' : 'token'
}, { immediate: true })
watch(method, () => { roleId.value = secret.value = '' })
watch([draft, path, key], () => { feedback.value = '' })
async function submit(save: boolean) {
  if (busy.value) return
  busy.value = true
  feedback.value = ''
  try {
    if (method.value === 'approle' && !authMount.value.trim()) throw new Error('Enter the AppRole mount.')
    if (save) {
      const { manager } = await credentialClient.saveSecretManager(draft.value)
      if (manager) {
        open.value = false
        emit('saved', manager)
      }
    } else {
      const { result } = await credentialClient.checkSecretManager({ draft: draft.value, path: path.value, key: key.value })
      feedback.value = result
    }
  } catch (e) { feedback.value = errorMessage(e) } finally { busy.value = false }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent class="max-h-[90vh] overflow-y-auto">
      <DialogHeader>
        <DialogTitle>{{ manager ? 'Edit' : 'Add' }} secret manager</DialogTitle>
        <DialogDescription>Workers read secrets directly from KV v2 when a credential is used.</DialogDescription>
      </DialogHeader>
      <form
        class="grid gap-4 text-sm"
        @submit.prevent.stop="submit(true)"
      >
        <fieldset
          :disabled="busy"
          class="grid gap-3"
        >
          <p
            v-if="usage?.length"
            class="text-muted-foreground"
          >
            Changes affect: {{ usage.join(', ') }}
          </p>
          <div class="grid grid-cols-2 gap-3">
            <label>Provider<SimpleSelect
              :model-value="provider"
              :options="[{value:'openbao',label:'OpenBao'},{value:'vault',label:'HashiCorp Vault'}]"
              @update:model-value="provider = $event ?? provider"
            /></label>
            <label>Name<Input
              v-model="name"
              required
            /></label>
          </div>
          <label>Server URL<Input
            v-model="origin"
            type="url"
            required
            placeholder="https://bao.example.com"
          /></label>
          <label>Authentication<SimpleSelect
            :model-value="method"
            :options="[{value:'token',label:'Token'},{value:'approle',label:'AppRole'}]"
            @update:model-value="method = $event ?? method"
          /></label>
          <template v-if="method === 'approle'">
            <p class="text-xs text-muted-foreground">
              Use a reusable Secret ID for unattended runs.
            </p>
            <label>Role ID<Input
              v-model="roleId"
              autocomplete="off"
            /></label>
          </template>
          <label>{{ method === 'token' ? 'Token' : 'Secret ID' }}<Input
            v-model="secret"
            type="password"
            autocomplete="new-password"
            :placeholder="manager ? 'Leave login fields blank to keep current credentials' : ''"
          /></label>
          <details>
            <summary class="cursor-pointer">
              Advanced · KV v2 mount: {{ mount }}
            </summary>
            <label>KV v2 mount<Input
              v-model="mount"
              required
            /></label>
            <label v-if="method === 'approle'">AppRole mount<Input v-model="authMount" /></label>
          </details>
          <details>
            <summary class="cursor-pointer">
              Check a known secret
            </summary>
            <label>Secret path<Input
              v-model="path"
              placeholder="orders/api"
            /></label>
            <label>Key<Input
              v-model="key"
              placeholder="token"
            /></label>
          </details>
        </fieldset>
        <p
          v-if="feedback"
          role="status"
        >
          {{ feedback }}
        </p>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            class="mr-auto"
            :disabled="busy"
            @click="submit(false)"
          >
            Test connection
          </Button>
          <Button
            type="button"
            variant="ghost"
            :disabled="busy"
            @click="open=false"
          >
            Cancel
          </Button>
          <Button
            type="submit"
            :disabled="busy"
          >
            Save
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>
</template>
