<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useId, watch } from 'vue'

import ItemPager from '@/components/ItemPager.vue'
import ResourceIcon from '@/components/ResourceIcon.vue'
import SegmentedControl from '@/components/SegmentedControl.vue'
import SimpleSelect from '@/components/SimpleSelect.vue'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import type { IconChoice } from '@/lib/resource-icons/catalog'
import { canonicalIconId, type IconFallback } from '@/lib/resource-icons/glyphs'

const props = defineProps<{
  label: string
  searchLabel: string
  defaultLabel: string
  fallback: IconFallback
  loadChoices: (signal: AbortSignal) => Promise<readonly string[]>
  disabled?: boolean
}>()
const model = defineModel<string | undefined>()
const id = useId()
const query = ref('')
const search = computed(() => query.value.trim())
const kind = ref('lucide')
const topic = ref<string>('all')
const first = ref(0)
const rows = 24
const grid = ref<HTMLElement>()
const tabs = [{ value: 'lucide', label: 'Icons' }, { value: 'emoji', label: 'Emoji' }]
const catalog = shallowRef<typeof import('@/lib/resource-icons/catalog')>()
const choices = shallowRef<readonly IconChoice[]>([])
const state = ref<'loading' | 'ready' | 'error'>('loading')
let request: AbortController | undefined

async function load() {
  request?.abort()
  const controller = new AbortController()
  request = controller
  state.value = 'loading'
  try {
    const [index, ids] = await Promise.all([import('@/lib/resource-icons/catalog'), props.loadChoices(controller.signal)])
    if (controller.signal.aborted) return
    const supported = new Set(ids.map(canonicalIconId))
    choices.value = index.choices.filter(({ id }) => supported.has(id))
    catalog.value = index
    state.value = 'ready'
  } catch {
    if (!controller.signal.aborted) state.value = 'error'
  }
}

onMounted(load)
onBeforeUnmount(() => request?.abort())

const kindChoices = computed(() => choices.value.filter((choice) => choice.kind === kind.value))
const topics = computed(() => {
  const topicIds = new Set(kindChoices.value.flatMap((choice) => choice.topics))
  const options = [...topicIds].map((value) => ({ value, label: catalog.value?.topicLabels[value] ?? value }))
  options.sort((a, b) => a.label.localeCompare(b.label))
  return [{ value: 'all', label: 'All topics' }, ...options]
})
const results = computed(() => {
  if (search.value) return catalog.value?.searchIcons(choices.value, search.value) ?? []
  return kindChoices.value.filter((choice) => topic.value === 'all' || choice.topics.includes(topic.value))
})
const page = computed(() => results.value.slice(first.value, first.value + rows))
// Show a stored alias as selected without changing it on an unrelated form save.
const selection = computed({
  get: () => model.value && canonicalIconId(model.value),
  set: (value) => { if (value !== selection.value) model.value = value },
})
const selectedLabel = computed(() => choices.value.find(({ id }) => id === selection.value)?.label ?? model.value)

watch(kind, () => { topic.value = 'all' })
watch([search, kind, topic], () => { first.value = 0 })
watch(page, async () => {
  await nextTick()
  if (grid.value) grid.value.scrollTop = 0
})
</script>

<template>
  <fieldset
    class="flex min-w-0 flex-col gap-2"
    :disabled="disabled"
  >
    <legend class="mb-1 text-sm font-medium">
      {{ label }}
    </legend>
    <Input
      v-model="query"
      type="search"
      :aria-label="searchLabel"
      placeholder="Search icons and emoji"
    />
    <div
      v-if="state === 'ready' && !search"
      class="flex flex-wrap items-center gap-2"
    >
      <SegmentedControl
        v-model="kind"
        :options="tabs"
        aria-label="Icon type"
      />
      <SimpleSelect
        v-model="topic"
        :options="topics"
        :disabled="disabled"
        aria-label="Icon topic"
        class="w-auto min-w-32 flex-1"
      />
    </div>
    <p
      v-if="state === 'loading'"
      role="status"
      class="text-sm text-muted-foreground"
    >
      Loading icons…
    </p>
    <div
      v-else-if="state === 'error'"
      class="flex flex-wrap items-center gap-2 text-sm text-muted-foreground"
    >
      <p role="status">
        Could not load icon choices.
      </p>
      <Button
        type="button"
        size="sm"
        variant="outline"
        @click="load"
      >
        Retry
      </Button>
    </div>
    <template v-else-if="results.length">
      <div
        ref="grid"
        class="grid max-h-40 grid-cols-2 gap-1 overflow-y-auto pe-1 sm:grid-cols-3"
      >
        <label
          v-for="choice in page"
          :key="choice.id"
          class="relative min-w-0"
        >
          <input
            v-model="selection"
            type="radio"
            :name="id"
            :value="choice.id"
            :aria-label="choice.label"
            class="peer absolute inset-0 size-full cursor-pointer opacity-0"
          >
          <span class="flex min-h-8 items-center gap-1.5 rounded-md border border-transparent p-1.5 text-xs peer-checked:border-primary/40 peer-checked:bg-primary/10 peer-focus-visible:outline-2 peer-focus-visible:outline-ring peer-hover:bg-muted">
            <ResourceIcon
              :icon="choice.id"
              :fallback="fallback"
            />
            <span
              class="truncate"
              :title="choice.label"
            >{{ choice.label }}</span>
          </span>
        </label>
      </div>
      <ItemPager
        v-if="results.length > rows"
        v-model:first="first"
        :rows="rows"
        :total="results.length"
      />
    </template>
    <p
      v-else
      role="status"
      class="text-sm text-muted-foreground"
    >
      No matching icons or emoji.
    </p>
    <div class="flex flex-wrap items-center justify-between gap-2 border-t pt-2">
      <div
        v-if="model"
        class="flex min-w-0 items-center gap-1.5 text-xs"
      >
        <ResourceIcon
          :icon="model"
          :fallback="fallback"
        />
        <span class="truncate">Selected: {{ selectedLabel }}</span>
      </div>
      <Button
        type="button"
        size="sm"
        variant="outline"
        :aria-pressed="!model"
        @click="model = undefined"
      >
        <ResourceIcon :fallback="fallback" />
        {{ defaultLabel }}
      </Button>
    </div>
  </fieldset>
</template>
