import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'

import { credentialClient } from '@/api/client'
import {
  BeginDatabaseCatalogResponseSchema,
  type GetDatabaseCatalogResponse,
  GetDatabaseCatalogResponseSchema,
} from '@/gen/wormation/v1/credential_pb'

import DatabaseCatalogPicker from './DatabaseCatalogPicker.vue'

vi.mock('@/api/client', () => ({
  credentialClient: { beginDatabaseCatalog: vi.fn(), getDatabaseCatalog: vi.fn() },
  errorMessage: (error: Error) => error.message,
}))

it('aborts at the deadline, retries and only offers the current page', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const begin = vi.mocked(credentialClient.beginDatabaseCatalog)
  begin.mockResolvedValue(create(BeginDatabaseCatalogResponseSchema, { jobId: 'job' }))
  const get = vi.mocked(credentialClient.getDatabaseCatalog)
  get.mockImplementationOnce(() => new Promise(() => {}))
    .mockResolvedValueOnce(create(GetDatabaseCatalogResponseSchema, { status: 'succeeded', names: ['orders'], nextOffset: 50 }))
    .mockResolvedValueOnce(create(GetDatabaseCatalogResponseSchema, { status: 'succeeded', names: [] }))
  const wrapper = mount(DatabaseCatalogPicker, { props: { label: 'Schema', credential: 'test' } })
  try {
    await wrapper.get('button').trigger('click')
    await flushPromises()
    await vi.advanceTimersByTimeAsync(15000)
    expect(get.mock.calls[0]?.[1]?.signal?.aborted).toBe(true)
    const click = async (label: string) => {
      const button = Array.from(document.querySelectorAll('button')).find(b => b.textContent.trim() === label)
      if (!button) throw new Error(label)
      button.click()
      await flushPromises()
    }
    await click('Retry')
    expect(wrapper.emitted('page')?.at(-1)).toEqual([['orders']])
    await click('Next page')
    expect(begin.mock.calls.at(-1)?.[0]).toMatchObject({ offset: 50 })
    expect(wrapper.emitted('page')?.at(-1)).toEqual([[]])
    expect(document.body.textContent).toContain('No matching database objects')
  } finally {
    wrapper.unmount()
    vi.useRealTimers()
    vi.clearAllMocks()
  }
})

it('ignores a catalog page from the previous schema and preserves manual entry', async () => {
  const begin = vi.mocked(credentialClient.beginDatabaseCatalog)
  begin.mockResolvedValue(create(BeginDatabaseCatalogResponseSchema, { jobId: 'old-job' }))
  let resolvePage: (page: GetDatabaseCatalogResponse) => void = () => { throw new Error('Lookup did not start') }
  const page = new Promise<GetDatabaseCatalogResponse>((resolve) => { resolvePage = resolve })
  vi.mocked(credentialClient.getDatabaseCatalog).mockImplementation(() => page)
  const picker = mount(DatabaseCatalogPicker, {
    props: { credential: 'credential', namespace: 'old', label: 'Table', modelValue: 'manually entered' },
  })
  await picker.get('button[aria-label="Browse table"]').trigger('click')
  await flushPromises()
  expect(begin.mock.calls[0]?.[0]).toMatchObject({ namespace: 'old' })
  await picker.setProps({ namespace: 'new' })
  expect(begin.mock.calls[0]?.[1]?.signal?.aborted).toBe(true)
  resolvePage(create(GetDatabaseCatalogResponseSchema, { status: 'succeeded', names: ['old-table'] }))
  await flushPromises()
  expect(picker.find('button[aria-label="Choose table"]').exists()).toBe(false)
  expect(picker.get('input').element.value).toBe('manually entered')
  picker.unmount()
})
