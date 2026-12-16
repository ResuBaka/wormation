<script setup lang="ts">
import { ChevronRight, Columns3, Database, Search, Table2, X } from '@lucide/vue'
import { computed, nextTick, onScopeDispose, reactive, ref, shallowRef } from 'vue'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { databaseCatalog } from './databaseCatalog'
import { identifier, sqlDragType, type Dialect } from './sql'

const props = defineProps<{
  credential: string; dialect: Dialect
}>()
const emit = defineEmits<{ insert: [text: string] }>()
const tree = ref<HTMLElement>()
const selected = ref<string[]>([])
const key = (path: string[]) => JSON.stringify(path)
const quote = (path: string[]) => identifier(props.dialect, ...(path.length === 3 ? path.slice(2) : path))
const icons = [Database, Table2, Columns3]
const types = ['namespace', 'class', 'property']

function branch(path: string[]) {
  const [namespace, relation] = path
  const page = databaseCatalog({ credential: props.credential, namespace, relation })
  const scope = relation ? `columns in ${quote(path)}` : namespace ? `tables in ${quote(path)}`
    : props.dialect === 'PostgreSQL' ? 'schemas' : 'databases'
  return reactive({ path, scope, ...page })
}
type Branch = ReturnType<typeof branch>
const branches = reactive(new Map<string, Branch>())
const rootPage = computed(() => branches.get('[]'))
const searching = shallowRef<Branch>()
const query = ref('')
let searchOpener: HTMLElement | undefined
function closeSearch() {
  searching.value = undefined
  searchOpener?.focus({ preventScroll: true })
  searchOpener = undefined
}
async function toggleSearch(event: MouseEvent, page?: Branch) {
  if (!page || searching.value === page) return closeSearch()
  searchOpener = event.currentTarget instanceof HTMLElement ? event.currentTarget : undefined
  query.value = page.search
  searching.value = page
  await nextTick()
  const input = tree.value?.querySelector('input')
  input?.focus()
  input?.select()
}
function applySearch(page: Branch, value: string) {
  if (searching.value === page) closeSearch()
  if (page.search === value) return
  page.search = value
  load(page)
}
onScopeDispose(() => release([]))

async function expand(path: string[]) {
  const page = branch(path)
  branches.set(key(path), page)
  await page.load()
}
void expand([])

function release(path: string[], includeSelf = true) {
  for (const [id, page] of branches) {
    if (!includeSelf && page.path.length === path.length) continue
    if (path.every((name, i) => page.path[i] === name)) {
      if (searching.value === page) {
        searching.value = undefined
        searchOpener = undefined
      }
      page.reset()
      branches.delete(id)
    }
  }
}
function load(page: Branch, offset = 0) {
  release(page.path, false)
  selected.value = page.path
  void page.load(offset)
}
function toggle(path: string[]) {
  selected.value = path
  if (branches.has(key(path))) release(path)
  else void expand(path)
}

type Row = { id: string; path: string[] } & (
  | { kind: 'controls'; page: Branch }
  | { kind: 'name'; name: string; expanded?: boolean }
)
const rows = computed(() => {
  const result: Row[] = []
  function visit(path: string[]) {
    const page = branches.get(key(path))
    if (!page) return
    result.push({ kind: 'controls', id: `controls:${key(path)}`, path, page })
    for (const name of page.names) {
      const child = [...path, name]
      const id = key(child)
      const expanded = child.length < 3 ? branches.has(id) : undefined
      result.push({ kind: 'name', id, name, path: child, expanded })
      if (expanded) visit(child)
    }
  }
  visit([])
  return result
})
const selectedId = computed(() => key(selected.value))
const tabStop = computed(() => selected.value.length ? selectedId.value : rows.value.find(row => row.kind === 'name')?.id)
const names = computed(() => [0, 1, 2].flatMap(depth => {
  if (depth > selected.value.length) return []
  const path = selected.value.slice(0, depth)
  return branches.get(key(path))?.names.map(label => ({
    label, type: types[depth], apply: quote([...path, label]),
  })) ?? []
}))

let drag: { token: string; path: string[] } | undefined
function start(event: DragEvent, path: string[]) {
  if (!event.dataTransfer) return
  selected.value = path
  drag = { token: crypto.getRandomValues(new Uint32Array(4)).join('-'), path }
  event.dataTransfer.effectAllowed = 'copy'
  event.dataTransfer.setData(sqlDragType, drag.token)
}
function takeDrop(token: string) {
  const source = drag
  drag = undefined
  if (source?.token === token && rows.value.some(row => row.id === key(source.path))) return quote(source.path)
}
defineExpose({ names, takeDrop })

function navigate(event: KeyboardEvent, path: string[]) {
  const items = Array.from(tree.value?.querySelectorAll<HTMLElement>('[role=treeitem]') ?? [])
  const index = items.findIndex(item => item === event.currentTarget)
  const expanded = branches.has(key(path))
  switch (event.key) {
    case 'ArrowDown': items[index + 1]?.focus(); break
    case 'ArrowUp': items[index - 1]?.focus(); break
    case 'ArrowRight':
      if (path.length < 3 && !expanded) toggle(path)
      else if (items[index + 1]?.ariaLevel === String(path.length + 1)) items[index + 1]?.focus()
      break
    case 'ArrowLeft':
      if (expanded) toggle(path)
      else items.slice(0, index).reverse().find(item => item.ariaLevel === String(path.length - 1))?.focus()
      break
    case 'Enter': emit('insert', quote(path)); break
    case ' ': selected.value = path; break
    default: return
  }
  event.preventDefault()
}
</script>

<template>
  <div class="sticky top-0 z-10 mb-1 flex items-center gap-1 bg-background py-1">
    <span class="mr-auto text-xs text-muted-foreground">Drag or press Enter</span>
    <Button
      size="icon-sm"
      variant="ghost"
      :aria-label="`Search ${rootPage?.scope}`"
      :title="`Search ${rootPage?.scope}`"
      :aria-expanded="searching === rootPage"
      @click="toggleSearch($event, rootPage)"
    >
      <Search />
    </Button>
    <Button
      size="sm"
      variant="outline"
      :disabled="!selected.length"
      @click="emit('insert', quote(selected))"
    >
      Insert
    </Button>
  </div>
  <div
    ref="tree"
    role="tree"
    aria-label="Database objects"
  >
    <div
      v-for="row in rows"
      :key="row.id"
      role="none"
      :style="{ paddingLeft: `${(row.kind === 'controls' ? row.path.length : row.path.length - 1) * 16}px` }"
    >
      <div
        v-if="row.kind === 'controls'"
        class="my-1 space-y-1 text-xs empty:hidden"
      >
        <div
          v-if="searching === row.page"
          class="flex items-center gap-0.5"
          @keydown.esc.prevent.stop="closeSearch"
        >
          <Input
            v-model="query"
            class="h-7 min-w-0 scroll-mt-12 shadow-none md:text-xs"
            maxlength="64"
            :aria-label="`Search ${row.page.scope}`"
            :placeholder="`Search ${row.page.scope}`"
            @keydown.enter.prevent.stop="applySearch(row.page, query)"
          />
          <Button
            variant="ghost"
            size="icon-sm"
            :aria-label="`Find ${row.page.scope}`"
            @click="applySearch(row.page, query)"
          >
            <Search />
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Close search"
            @click="closeSearch"
          >
            <X />
          </Button>
        </div>
        <button
          v-else-if="row.page.search"
          type="button"
          class="flex max-w-full items-center gap-1 rounded bg-muted px-2 py-1 text-muted-foreground hover:text-foreground"
          :aria-label="`Clear ${row.page.scope} filter: ${row.page.search}`"
          :title="`Clear filter: ${row.page.search}`"
          @click="applySearch(row.page, '')"
        >
          <span class="truncate">{{ row.page.search }}</span>
          <X class="size-3 shrink-0" />
        </button>
        <div
          v-if="row.page.currentOffset || row.page.nextOffset !== undefined"
          class="flex justify-between"
        >
          <Button
            size="sm"
            variant="ghost"
            :disabled="row.page.loading || !row.page.currentOffset"
            @click="load(row.page, Math.max(0, row.page.currentOffset - 50))"
          >
            Previous
          </Button>
          <Button
            size="sm"
            variant="ghost"
            :disabled="row.page.loading || row.page.nextOffset === undefined"
            @click="load(row.page, row.page.nextOffset)"
          >
            Next
          </Button>
        </div>
        <p
          v-if="row.page.loading || row.page.message"
          role="status"
          class="wrap-anywhere text-muted-foreground"
        >
          {{ row.page.loading ? 'Loading…' : row.page.message }}
        </p>
        <Button
          v-if="row.page.retry !== undefined"
          size="sm"
          variant="outline"
          @click="load(row.page, row.page.retry)"
        >
          Retry
        </Button>
      </div>
      <div
        v-else
        role="treeitem"
        :aria-level="row.path.length"
        :aria-expanded="row.expanded"
        :aria-label="row.name"
        :aria-selected="selectedId === row.id"
        :tabindex="tabStop === row.id ? 0 : -1"
        class="flex h-7 scroll-mt-12 cursor-grab items-center gap-1.5 rounded px-1 hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring aria-selected:bg-accent aria-selected:text-accent-foreground"
        draggable="true"
        :title="quote(row.path)"
        @focus="selected = row.path"
        @click="selected = row.path"
        @keydown.self="navigate($event, row.path)"
        @dragstart="start($event, row.path)"
        @dragend="drag = undefined"
      >
        <button
          v-if="row.expanded !== undefined"
          type="button"
          tabindex="-1"
          :aria-label="`${row.expanded ? 'Collapse' : 'Expand'} ${row.name}`"
          class="grid size-5 shrink-0 cursor-pointer place-items-center"
          @click.stop="toggle(row.path)"
        >
          <ChevronRight
            class="size-4"
            :class="{ 'rotate-90': row.expanded }"
          />
        </button>
        <span
          v-else
          class="w-5 shrink-0"
        />
        <component
          :is="icons[row.path.length - 1]"
          class="size-3.5 shrink-0 text-muted-foreground"
        />
        <span class="truncate font-mono text-xs">{{ row.name }}</span>
        <button
          v-if="row.expanded"
          type="button"
          class="ml-auto grid size-6 shrink-0 cursor-pointer place-items-center rounded text-muted-foreground hover:bg-background hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          :aria-label="`Search ${branches.get(row.id)?.scope}`"
          :title="`Search ${branches.get(row.id)?.scope}`"
          :aria-expanded="searching === branches.get(row.id)"
          @click.stop="toggleSearch($event, branches.get(row.id))"
        >
          <Search class="size-3.5" />
        </button>
      </div>
    </div>
  </div>
</template>
