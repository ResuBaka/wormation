import { create } from '@bufbuild/protobuf'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { reactive } from 'vue'
import { afterEach, expect, it, vi } from 'vitest'
import { credentialClient } from '@/api/client'
import {
  BeginDatabaseCatalogResponseSchema, GetDatabaseCatalogResponseSchema, type GetDatabaseCatalogResponse,
} from '@/gen/wormation/v1/credential_pb'
import SqlSchemaTree from './SqlSchemaTree.vue'
import SqlField from './SqlField.vue'

const auth = reactive({ user: { tenantId: 'original' } })
vi.mock('@/stores/auth', () => ({ useAuthStore: () => auth }))
vi.mock('@codemirror/lang-sql', () => { throw new Error('Language unavailable') })
vi.mock('@/api/client', () => ({
  credentialClient: { beginDatabaseCatalog: vi.fn(), getDatabaseCatalog: vi.fn() },
  errorMessage: (error: Error) => error.message,
}))
enableAutoUnmount(afterEach)
afterEach(() => vi.resetAllMocks())

const begin = vi.mocked(credentialClient.beginDatabaseCatalog)
const get = vi.mocked(credentialClient.getDatabaseCatalog)
const page = (names: string[], nextOffset?: number) =>
  create(GetDatabaseCatalogResponseSchema, { status: 'succeeded', names, nextOffset })

function deferredPage() {
  let resolve: (value: GetDatabaseCatalogResponse) => void = () => { throw new Error('Missing resolver') }
  const promise = new Promise<GetDatabaseCatalogResponse>(done => { resolve = done })
  return { promise, resolve }
}

async function open() {
  begin.mockResolvedValue(create(BeginDatabaseCatalogResponseSchema, { jobId: 'job' }))
  get.mockResolvedValueOnce(page(['sales', 'archive']))
  const tree = mount(SqlSchemaTree, { props: { credential: 'test', dialect: 'PostgreSQL' }, attachTo: document.body })
  await flushPromises()
  async function click(label: string) {
    const button = tree.findAll('button').find(b => b.attributes('aria-label') === label || b.text() === label)
    if (!button) throw new Error(label)
    await button.trigger('click')
    await flushPromises()
  }
  return { tree, click }
}

it('pages and searches only the requested branch and completes the selected path', async () => {
  const { tree, click } = await open()
  expect(begin).toHaveBeenCalledTimes(1)
  get.mockResolvedValueOnce(page(['orders'], 50)).mockResolvedValueOnce(page(['orders']))
    .mockResolvedValueOnce(page(['customer_id'])).mockResolvedValueOnce(page(['order_view']))
    .mockResolvedValueOnce(page([]))
  await click('Expand sales')
  await click('Expand archive')
  await click('Expand orders')
  expect(begin.mock.calls.at(-1)?.[0]).toMatchObject({ namespace: 'sales', relation: 'orders' })
  expect(tree.vm.names.map(n => n.apply)).toEqual(['"sales"', '"archive"', '"sales"."orders"', '"customer_id"'])
  await click('Next')
  expect(begin.mock.calls.at(-1)?.[0]).toMatchObject({ namespace: 'sales', offset: 50 })
  expect(tree.text()).not.toContain('customer_id')
  expect(tree.text()).toContain('order_view')
  expect(tree.find('input').exists()).toBe(false)
  await click('Search tables in "sales"')
  const search = tree.get('input[aria-label*=sales]')
  expect(document.activeElement).toBe(search.element)
  await search.setValue('missing')
  await search.trigger('keydown.enter')
  await flushPromises()
  expect(begin.mock.calls.at(-1)?.[0]).toMatchObject({ namespace: 'sales', offset: 0, search: 'missing' })
  expect(tree.text()).toContain('No matching')
  expect(tree.find('input').exists()).toBe(false)
  get.mockResolvedValueOnce(page(['order_view']))
  await click('Clear tables in "sales" filter: missing')
  expect(tree.text()).toContain('order_view')
  expect(tree.text()).toContain('orders')
  const archive = tree.get('[role=treeitem][title*=archive][aria-level="1"]')
  await archive.trigger('keydown', { key: 'ArrowRight' })
  expect(document.activeElement?.textContent?.trim()).toBe('orders')
  await tree.get('[aria-selected=true]').trigger('keydown', { key: 'Enter' })
  expect(tree.emitted('insert')).toEqual([['"archive"."orders"']])
})

it('retries a denied branch and ignores a late page after collapse', async () => {
  const { tree, click } = await open()
  const pending = deferredPage()
  get.mockResolvedValueOnce(create(GetDatabaseCatalogResponseSchema, { status: 'failed', error: 'Denied' }))
    .mockReturnValueOnce(pending.promise)
  await click('Expand sales')
  expect(tree.text()).toContain('Denied')
  await click('Retry')
  await click('Collapse sales')
  expect(get.mock.calls.at(-1)?.[1]?.signal?.aborted).toBe(true)
  pending.resolve(page(['stale']))
  await flushPromises()
  expect(tree.text()).not.toContain('stale')
  expect(tree.vm.names.map(n => n.label)).toEqual(['sales', 'archive'])
})

it.each([
  ['sales', 'archive', 'sales'],
  ['missing', 'archive', 'archive'],
  [undefined, undefined, 'public'],
])('prefers configured %s then recent %s then public', async (namespace, recent, expected) => {
  begin.mockResolvedValue(create(BeginDatabaseCatalogResponseSchema, { jobId: 'job' }))
  get.mockResolvedValueOnce(page(['archive', 'public', 'sales'])).mockResolvedValueOnce(page(['orders']))
  const tree = mount(SqlSchemaTree, {
    props: { credential: 'test', dialect: 'PostgreSQL', namespace, previous: { namespace: recent, expanded: [] } },
  })
  await flushPromises()
  expect(begin).toHaveBeenCalledTimes(2)
  expect(begin.mock.calls[1]?.[0]).toMatchObject({ namespace: expected, relation: undefined })
  expect(tree.get('[aria-selected=true]').text()).toBe(expected)
  expect(tree.vm.names.at(-1)?.apply).toBe(`"${expected}"."orders"`)
})

it('verifies a connection database beyond page one without filtering the root list', async () => {
  begin.mockResolvedValue(create(BeginDatabaseCatalogResponseSchema, { jobId: 'job' }))
  get.mockResolvedValueOnce(page(['archive'], 50)).mockResolvedValueOnce(page(['shop', 'shop_old']))
    .mockResolvedValueOnce(page(['orders']))
  const tree = mount(SqlSchemaTree, {
    props: { credential: 'test', dialect: 'MariaDB', connectionDatabase: 'shop' },
  })
  await flushPromises()
  expect(begin.mock.calls[1]?.[0]).toMatchObject({ search: 'shop' })
  expect(begin.mock.calls[2]?.[0]).toMatchObject({ namespace: 'shop', search: '' })
  expect(tree.findAll('[role=treeitem]').map(row => row.text())).toEqual(['shop', 'orders', 'archive'])
})

it('refreshes expanded branches and discards cancelled column requests', async () => {
  const { tree, click } = await open()
  const pending = deferredPage()
  get.mockResolvedValueOnce(page(['orders'])).mockReturnValueOnce(pending.promise)
    .mockResolvedValueOnce(page(['archive', 'sales'])).mockResolvedValueOnce(page(['orders', 'new_table']))
    .mockResolvedValueOnce(page(['new_column']))
  await click('Expand sales')
  await click('Expand orders')
  await click('Refresh schema browser')
  expect(get.mock.calls[2]?.[1]?.signal?.aborted).toBe(true)
  pending.resolve(page(['stale']))
  await flushPromises()
  expect(tree.text()).toContain('new_table')
  expect(tree.text()).toContain('new_column')
  expect(tree.text()).not.toContain('stale')
})

it('keeps an explicit root filter on refresh instead of reopening the default schema', async () => {
  const { tree, click } = await open()
  get.mockResolvedValueOnce(page(['archive'])).mockResolvedValueOnce(page(['archive']))
  await click('Search schemas')
  const search = tree.get('input[aria-label*=schemas]')
  await search.setValue('arch')
  await search.trigger('keydown.enter')
  await flushPromises()
  await click('Refresh schema browser')
  expect(begin).toHaveBeenCalledTimes(3)
  expect(begin.mock.calls.at(-1)?.[0]).toMatchObject({ search: 'arch', offset: 0 })
  expect(tree.get('[role=treeitem]').attributes('aria-expanded')).toBe('false')
})

it('restores a table expanded on a later page of a filtered list', async () => {
  const { tree, click } = await open()
  get.mockResolvedValueOnce(page(['orders'])).mockResolvedValueOnce(page(['product_a'], 50))
    .mockResolvedValueOnce(page(['product_z'])).mockResolvedValueOnce(page(['old_column']))
    .mockResolvedValueOnce(page(['sales', 'warehouse'])).mockResolvedValueOnce(page(['product_z']))
    .mockResolvedValueOnce(page(['updated_column']))
  await click('Expand sales')
  await click('Search tables in "sales"')
  const search = tree.get('input[aria-label*=sales]')
  await search.setValue('product')
  await search.trigger('keydown.enter')
  await flushPromises()
  await click('Next')
  await click('Expand product_z')
  await click('Refresh schema browser')
  expect(begin.mock.calls.at(-2)?.[0]).toMatchObject({ namespace: 'sales', offset: 50, search: 'product' })
  expect(tree.text()).toContain('updated_column')
})

it('preserves fallback edits across credential changes and closes on tenant changes', async () => {
  begin.mockResolvedValue(create(BeginDatabaseCatalogResponseSchema, { jobId: 'job' }))
  const pending = deferredPage()
  get.mockResolvedValueOnce(page(['odd`name'])).mockReturnValue(pending.promise)
  const field = mount(SqlField, {
    props: { inputId: 'query', label: 'SQL', dialect: 'MySQL', credential: 'one', modelValue: 'SELECT 1' },
    global: { stubs: { NodeEditorDialog: {
      props: ['open'], template: '<div v-if="open" role="dialog"><slot name="toolbar"/><slot/></div>',
    } } },
  })
  await field.get('button').trigger('click')
  await field.get('[role=dialog] button').trigger('click')
  await vi.waitFor(() => expect(field.find('textarea#query-expanded').exists()).toBe(true))
  const draft = field.get<HTMLTextAreaElement>('textarea#query-expanded').element
  draft.setSelectionRange(7, 8)
  await field.get('[role=treeitem]').trigger('keydown', { key: 'Enter' })
  expect(draft.value).toBe('SELECT `odd``name`')
  expect(field.get('[role=treeitem]').attributes('aria-expanded')).toBe('true')
  await flushPromises()
  await field.setProps({ credential: 'two' })
  await flushPromises()
  expect(get.mock.calls[1]?.[1]?.signal?.aborted).toBe(true)
  expect(field.text()).not.toContain('odd`name')
  expect(draft.value).toBe('SELECT `odd``name`')
  auth.user.tenantId = 'new'
  await flushPromises()
  expect(get.mock.calls[2]?.[1]?.signal?.aborted).toBe(true)
  pending.resolve(page(['stale']))
  await flushPromises()
  expect(field.find('[role=dialog]').exists()).toBe(false)
  expect(field.emitted('update:modelValue')).toBeUndefined()
})
