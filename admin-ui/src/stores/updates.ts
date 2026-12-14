import { defineStore } from 'pinia'
import { computed, ref, shallowRef, watch } from 'vue'

import { systemClient } from '@/api/client'
import { UpdateCheckState, type GetUpdateStatusResponse } from '@/gen/wormation/v1/system_pb'
import { useAuthStore } from './auth'

export const useUpdatesStore = defineStore('updates', () => {
  const auth = useAuthStore()
  const status = shallowRef<GetUpdateStatusResponse>()
  const busy = ref(false)
  const failed = ref(false)
  const session = computed(() => auth.installationAdmin && !auth.needsTenantSelection && !auth.tenantContextStale ? auth.user : undefined)
  const indicator = computed(() => {
    const s = status.value
    if (!session.value || !s || !(s.releasesBehind || s.installedVersionYanked)) return
    const count = s.releasesBehind
    const urgent = s.hasSecurityUpdates || s.installedVersionYanked
    const warning = s.installedVersionYanked ? 'Release yanked' : s.hasSecurityUpdates ? 'Security update' : ''
    const distance = `${count} release${count === 1 ? '' : 's'} behind`
    const label = [warning, count ? distance : '', s.latestVersion ? `latest v${s.latestVersion}` : ''].filter(Boolean).join(' — ')
    return { count, urgent, warning, label }
  })

  let pending: AbortController | undefined
  async function load(manual: boolean) {
    if (!session.value || busy.value || (manual && status.value?.state === UpdateCheckState.DISABLED)) return
    const controller = new AbortController()
    pending = controller
    busy.value = true
    const options = { signal: controller.signal, timeoutMs: 15000 }
    try {
      const result = manual
        ? await systemClient.checkForUpdates({}, options)
        : await systemClient.getUpdateStatus({}, options)
      if (!controller.signal.aborted) {
        status.value = result
        failed.value = false
      }
    } catch {
      if (!controller.signal.aborted) failed.value = true
    } finally {
      if (!controller.signal.aborted) busy.value = false
    }
  }

  watch(session, (user, _, cleanup) => {
    if (!user) return
    void load(false)
    let due = false
    function refresh() {
      if (due && !document.hidden) {
        due = false
        void load(false)
      }
    }
    const timer = window.setInterval(() => {
      due = true
      refresh()
    }, 30 * 60 * 1000)
    document.addEventListener('visibilitychange', refresh)
    cleanup(() => {
      pending?.abort()
      window.clearInterval(timer)
      document.removeEventListener('visibilitychange', refresh)
      status.value = undefined
      busy.value = failed.value = false
    })
  }, { immediate: true, flush: 'sync' })
  return { status, indicator, busy, failed, checkNow: () => load(true) }
})
