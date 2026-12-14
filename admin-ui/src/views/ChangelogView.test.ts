import { create } from '@bufbuild/protobuf'
import { createPinia } from 'pinia'
import { useUpdatesStore } from '@/stores/updates'
import { GetUpdateStatusResponseSchema, UpdateCheckState } from '@/gen/wormation/v1/system_pb'
import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'

import { systemClient } from '@/api/client'
import { ChangelogAvailability as Status, GetChangelogResponseSchema } from '@/gen/wormation/v1/system_pb'

import ChangelogView from './ChangelogView.vue'

vi.mock('@/api/client', () => ({
  systemClient: { getChangelog: vi.fn() },
  errorMessage: (error: Error) => error.message,
}))

const request = vi.mocked(systemClient.getChangelog)
const mountView = () => mount(ChangelogView, { global: { plugins: [createPinia()], stubs: { RouterLink: true } } })

it('distinguishes available security updates, stale results and withdrawn builds from history', async () => {
  request.mockResolvedValueOnce(create(GetChangelogResponseSchema, { releases: [{ version: '1.0.0', isCurrent: true }] }))
  const view = mountView()
  const store = useUpdatesStore()
  store.status = create(GetUpdateStatusResponseSchema, {
    state: UpdateCheckState.SECURITY_UPDATE_AVAILABLE, installedVersionYanked: true,
    lastError: 'Offline', succeededAt: '2026-01-03T00:00:00Z', newerReleasesTruncated: true,
    newerReleases: [{ version: '1.0.1', hasSecurityChanges: true, compareUrl: 'javascript:bad',
      sections: [{ title: 'Fixed', items: ['Fix XSS'] }, { title: 'Security', items: ['Change'] }],
      securityMatches: [{ sectionTitle: 'Fixed', itemText: 'Fix XSS', indicator: 'XSS' }, { sectionTitle: 'Security', itemText: 'Change' }] }],
  })
  await flushPromises()
  expect(view.text()).toContain('yanked upstream')
  expect(view.text()).toContain('Showing results from')
  expect(view.text()).toContain('Showing 50')
  const [available, installed] = view.findAll('article')
  expect(available?.text()).toContain('Available')
  expect(available?.text()).not.toContain('Installed')
  expect(available?.find('a').exists()).toBe(false)
  expect(available?.text()).toContain('Security section')
  expect(available?.findAll('li')[0]?.text()).toContain('XSSFix XSS')
  expect(installed?.text()).toContain('Installed')
  store.status = create(GetUpdateStatusResponseSchema, { state: UpdateCheckState.ERROR, lastError: 'Offline' })
  await flushPromises()
  expect(view.text()).toContain('Update check failed')
  store.status = create(GetUpdateStatusResponseSchema, { state: UpdateCheckState.DISABLED })
  await flushPromises()
  expect(view.text()).not.toContain('Check now')
  expect(view.text()).toContain('Update checks disabled')
})

it('groups, filters and sanitizes versioned changes', async () => {
  request.mockResolvedValueOnce(create(GetChangelogResponseSchema, {
    installedVersion: '1.2.0', availability: Status.AVAILABLE,
    releases: [
      { version: '1.2.0', isCurrent: true, releaseDate: '2026-01-03', sections: [
        { title: 'Added', items: ['**New** `node` <script>alert(1)</script> <b>raw</b> ![bad](https://example.org)'] },
        { title: 'Fixed', items: ['Timeout'] },
      ] },
      { version: '1.1.0', yanked: true, summary: 'Initial release.' },
    ],
  }))
  const view = mountView()
  await flushPromises()
  expect(view.get('strong').text()).toBe('New')
  expect(view.get('code').text()).toBe('node')
  expect(view.find('script,b,img').exists()).toBe(false)
  expect(view.findAll('time').map(t => t.text())).toEqual(['2026-01-03'])
  expect(view.text()).toContain('Installed')
  expect(view.text()).toContain('Yanked')
  const search = view.get('input')
  await search.setValue('1.1.0')
  expect(view.get('article').text()).toContain('Initial release.')
  await search.setValue('timeout')
  expect(view.get('h3').text()).toBe('Fixed')
  await view.findAll('button').find(b => b.text() === 'Added')?.trigger('click')
  expect(view.text()).toContain('No matching')
  await search.setValue('')
  expect(view.findAll('h3').map(h => h.text())).toEqual(['Added'])
})

it('retries failures and distinguishes prior history from missing data', async () => {
  request.mockRejectedValueOnce(Error('Disconnected')).mockResolvedValueOnce(create(GetChangelogResponseSchema, {
    installedVersion: '2.0.0', availability: Status.PARTIAL, releases: [{ version: '1.0.0' }],
  }))
  const view = mountView()
  await flushPromises()
  expect(view.get('[role=alert]').text()).toContain('Disconnected')
  await view.get('button').trigger('click')
  await flushPromises()
  expect(view.text()).toContain('No dedicated entry')
  expect(view.text()).toContain('v1.0.0')
  request.mockResolvedValueOnce(create(GetChangelogResponseSchema, { installedVersion: '2.0.0', availability: Status.UNAVAILABLE }))
  const empty = mountView()
  await flushPromises()
  expect(empty.text()).toContain('v2.0.0')
  expect(empty.text()).toContain('unavailable')
})
