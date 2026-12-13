<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { errorMessage, teamClient } from '@/api/client'
import { Button } from '@/components/ui/button'
import { useConfirm } from '@/composables/useConfirm'
import type { GetLoginPolicyResponse } from '@/gen/wormation/v1/team_pb'
import { useAuthStore } from '@/stores/auth'

const props = defineProps<{ installation?: boolean }>()
const emit = defineEmits<{ changed: [] }>()
const auth = useAuthStore()
const policy = ref<GetLoginPolicyResponse>()
const confirm = useConfirm()
const error = ref('')
const busy = ref(false)
async function load() {
  try {
    policy.value = await teamClient.getLoginPolicy({})
  } catch (e) {
    error.value = errorMessage(e)
  }
}
onMounted(load)
async function change() {
  if (!policy.value) return
  const { localLogin, tenantName } = policy.value
  if (
    !(await confirm({
      title: localLogin ? 'Require SSO?' : 'Restore password sign-in?',
      message: localLogin
        ? `Password sessions will lose access to ${tenantName}. Only SSO sign-in will work.`
        : `Allow local accounts to sign in to ${tenantName} with their password.`,
      confirmLabel: localLogin ? 'Require SSO' : 'Allow passwords',
      destructive: localLogin,
    }))
  )
    return
  busy.value = true
  error.value = ''
  try {
    await teamClient.setLocalLogin({ enabled: !localLogin })
    await load()
    emit('changed')
  } catch (e) {
    error.value = errorMessage(e)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <section class="grid justify-items-start gap-3 text-sm">
    <h2 class="text-lg font-semibold">
      Sign-in policy · {{ policy?.tenantName }}
    </h2>
    <p
      v-if="error"
      role="alert"
      class="text-destructive"
    >
      {{ error }}
    </p>
    <template v-if="policy">
      <p>{{ policy.localLogin ? 'Password sign-in allowed' : 'SSO required' }}</p>
      <p v-if="auth.user?.role !== 'owner'">
        Ask a tenant owner to change this policy in Team.
      </p>
      <template v-else>
        <p v-if="policy.localLogin && !policy.configured">
          An installation administrator must activate SSO for this tenant first.
        </p>
        <template v-else-if="policy.localLogin && !policy.verified">
          <p>
            Sign in with SSO, have an owner promote the SSO account to owner, then verify again as that owner.
            Verification lasts ten minutes.
          </p>
          <Button
            as="a"
            variant="outline"
            :href="`/auth/oidc/start?next=/admin/settings/${props.installation ? 'authentication' : 'team'}`"
          >
            Verify with SSO
          </Button>
        </template>
        <Button
          variant="outline"
          :disabled="busy || (policy.localLogin && !policy.verified)"
          @click="change"
        >
          {{ policy.localLogin ? 'Require SSO (disable password sign-in)' : 'Allow password sign-in' }}
        </Button>
      </template>
    </template>
  </section>
</template>
