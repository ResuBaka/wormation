import { base64Encode } from '@bufbuild/protobuf/wire'

import { teamClient } from '@/api/client'
import { csrfToken } from '@/api/session'
import type { TenantLogo, TenantMembership } from '@/gen/wormation/v1/team_pb'

export type TenantIdentity = Pick<TenantMembership, 'id' | 'icon' | 'logoVersion' | 'hasLogo'>
export function tenantSearchText(t: Pick<TenantMembership, 'name' | 'slug' | 'description' | 'tags'>) {
  return [t.name, t.slug, t.description, ...t.tags].join(' ')
}

const cache = new Map<string, string>()
const pending = new Map<string, Promise<string | undefined>>()
const waiting: Array<() => void> = []
let available = 4
let session: string | undefined

function currentSession() {
  const token = csrfToken()
  if (session !== token) {
    cache.clear()
    pending.clear()
    session = token
  }
  return token
}

export function rememberLogo(id: string, logo: TenantLogo) {
  currentSession()
  const src = `data:${logo.mimeType};base64,${base64Encode(logo.data)}`
  cache.set(`${id}:${logo.version}`, src)
  const oldest = cache.keys().next().value
  if (cache.size > 32 && oldest) cache.delete(oldest)
  return src
}

async function fetchLogo(id: string, version: string, token: string | undefined) {
  if (available) available--
  else await new Promise<void>(resolve => waiting.push(resolve))
  try {
    if (currentSession() !== token) return
    const { logo } = await teamClient.getTenantLogo({ tenantId: id }, { timeoutMs: 8000 })
    if (logo?.version === version && currentSession() === token) return rememberLogo(id, logo)
  } finally {
    const next = waiting.shift()
    if (next) next()
    else available++
  }
}

export async function tenantLogo(id: string, version: string) {
  const token = currentSession()
  const key = `${id}:${version}`
  if (cache.has(key)) return cache.get(key)
  if (pending.has(key)) return pending.get(key)
  const request = fetchLogo(id, version, token).finally(() => {
    if (pending.get(key) === request) pending.delete(key)
  })
  pending.set(key, request)
  return request
}
