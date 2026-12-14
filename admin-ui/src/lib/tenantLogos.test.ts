import { create } from '@bufbuild/protobuf'
import { expect, it, vi } from 'vitest'

import { teamClient } from '@/api/client'
import { safeDestination } from '@/api/session'
import { GetTenantLogoResponseSchema } from '@/gen/wormation/v1/team_pb'

import { tenantLogo, tenantSearchText } from './tenantLogos'

vi.mock('@/api/client', () => ({ teamClient: { getTenantLogo: vi.fn() } }))

it('deduplicates requests, bounds concurrency and ignores mismatched versions', async () => {
  const rpc = vi.mocked(teamClient.getTenantLogo)
  let active = 0
  let peak = 0
  rpc.mockImplementation(async () => {
    peak = Math.max(peak, ++active)
    await Promise.resolve()
    active--
    return create(GetTenantLogoResponseSchema, { logo: { data: Uint8Array.of(42), mimeType: 'image/png', version: 'v1' } })
  })
  const requests = Array.from({ length: 20 }, (_, i) => tenantLogo(String(i % 10), 'v1'))
  expect(new Set(await Promise.all(requests))).toEqual(new Set(['data:image/png;base64,Kg==']))
  expect(peak).toBe(4)
  await tenantLogo('0', 'v1')
  expect(rpc).toHaveBeenCalledTimes(10)
  expect(await tenantLogo('0', 'v2')).toBeUndefined()
  expect(rpc).toHaveBeenCalledTimes(11)
})

it('searches descriptions and tags alongside tenant identities', () => {
  const text = tenantSearchText({ name: 'HQ', slug: 'east', tags: ['finance', 'sales'], description: 'Operations' })
  for (const word of ['HQ', 'east', 'finance', 'sales', 'Operations']) expect(text).toContain(word)
})

it('retains local destinations without redirect loops or external navigation', () => {
  for (const path of ['//example.org', '/\\example.org', '/\t/example.org', '/a/..//example.org', '/select-tenant', '/login?redirect=/']) {
    expect(safeDestination(path)).toBe('/flows')
  }
  for (const path of ['/oauth/authorize?client_id=abc', '/tables/123#row', '/flows?folder=abc']) {
    expect(safeDestination(path)).toBe(path)
  }
})
