import type { Node } from '@xyflow/vue'
import { onMounted, onUnmounted, ref, shallowRef, watch, type Ref } from 'vue'
import { flowClient } from '@/api/client'
import type { NodeData } from './convert'

export function useNodeDiagnostics(nodes: Ref<Node<NodeData>[]>) {
  const warnings = shallowRef(new Map<string, string>())
  const refresh = ref(0)
  const recheck = () => { refresh.value++ }
  onMounted(() => window.addEventListener('focus', recheck))
  onUnmounted(() => window.removeEventListener('focus', recheck))

  // Ignore selection, positions and pinned payloads. Validate edits in batches
  // and discard replies for a canvas that has since changed.
  const inputs = () => nodes.value.flatMap(({ id, data }) => data ? [{
    id, type: data.type, behaviorVersion: data.behaviorVersion, configJson: JSON.stringify(data.config),
    disabled: data.disabled, settings: data.settings,
  }] : [])
  let checked = new Map<string, string>()
  watch([() => JSON.stringify(inputs()), refresh], ([, revision], [, previous], cleanup) => {
    if (revision !== previous) checked.clear()
    const abort = new AbortController()
    const timer = window.setTimeout(async () => {
      const current = inputs()
      const keys = new Map(current.map(node => [node.id, JSON.stringify(node)]))
      const changed = current.filter(node => checked.get(node.id) !== keys.get(node.id))
      const next = new Map([...warnings.value].filter(([id]) => keys.has(id)))
      try {
        if (changed.length) {
          const reply = await flowClient.inspectNodeConfigs({ nodes: changed }, { signal: abort.signal })
          if (abort.signal.aborted) return
          for (const { id } of changed) next.delete(id)
          for (const [id, message] of Object.entries(reply.warnings)) next.set(id, message)
        }
        checked = keys
        warnings.value = next
      } catch {
        // Keep the last known issues until the next edit or window focus.
      }
    }, 300)
    cleanup(() => {
      window.clearTimeout(timer)
      abort.abort()
    })
  }, { immediate: true })
  return warnings
}
