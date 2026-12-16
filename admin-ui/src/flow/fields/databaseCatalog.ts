import { ref } from 'vue'
import { credentialClient, errorMessage } from '@/api/client'

function pause(signal: AbortSignal) {
  return new Promise<void>((resolve) => {
    const resume = () => {
      clearTimeout(timer)
      signal.removeEventListener('abort', resume)
      resolve()
    }
    const timer = setTimeout(resume, 500)
    if (signal.aborted) resume()
    else signal.addEventListener('abort', resume, { once: true })
  })
}

export function databaseCatalog(props: {
  credential?: string; namespace?: string; relation?: string; readonly?: boolean
}, onPage?: (names: string[]) => void) {
  const search = ref('')
  const names = ref<string[]>([])
  const currentOffset = ref(0)
  const nextOffset = ref<number>()
  const loading = ref(false)
  const message = ref('')
  const retry = ref<number>()
  let request: AbortController | undefined
  let activeSearch = ''

  function reset() {
    request?.abort()
    search.value = ''
    names.value = []
    currentOffset.value = 0
    nextOffset.value = undefined
    loading.value = false
    message.value = ''
    retry.value = undefined
  }

  async function load(offset = 0, restoredSearch?: string) {
    const { credential, namespace, relation } = props
    if (!credential || props.readonly) return
    request?.abort()
    request = new AbortController()
    const { signal } = request
    const deadline = Date.now() + 15000
    const options = () => ({ signal, timeoutMs: Math.max(1, Math.min(12000, deadline - Date.now())) })
    const timer = setTimeout(() => {
      if (signal.aborted) return
      request?.abort()
      retry.value = offset
      message.value = 'Database lookup timed out. You can enter the name manually.'
      loading.value = false
    }, 15000)
    signal.addEventListener('abort', () => clearTimeout(timer), { once: true })
    retry.value = undefined
    onPage?.([])
    if (restoredSearch !== undefined) search.value = activeSearch = restoredSearch
    else if (offset === 0) activeSearch = search.value
    names.value = []
    nextOffset.value = undefined
    loading.value = true
    message.value = ''
    try {
      const { jobId } = await credentialClient.beginDatabaseCatalog({
        credentialId: credential,
        namespace,
        relation,
        search: activeSearch,
        offset,
      }, options())
      while (!signal.aborted && Date.now() < deadline) {
        const job = await credentialClient.getDatabaseCatalog({ jobId }, options())
        if (signal.aborted) return
        if (job.status === 'failed') throw new Error(job.error || 'Could not load database objects.')
        if (job.status === 'succeeded') {
          names.value = job.names
          onPage?.(job.names)
          currentOffset.value = offset
          nextOffset.value = job.nextOffset
          if (!names.value.length) message.value = 'No matching database objects.'
          return true
        }
        await pause(signal)
      }
      if (!signal.aborted) throw new Error('Database lookup timed out. You can enter the name manually.')
    } catch (failure) {
      if (!signal.aborted) {
        retry.value = offset
        message.value = errorMessage(failure)
      }
    } finally {
      clearTimeout(timer)
      if (!signal.aborted) loading.value = false
    }
  }

  return {
    search, names, currentOffset, nextOffset, loading, message, retry, reset, load,
    position: () => ({ search: activeSearch, offset: currentOffset.value }),
  }
}
