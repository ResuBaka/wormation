<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowRef } from 'vue'

import { errorMessage, systemClient } from '@/api/client'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import WorkflowChatReply from '@/components/WorkflowChatReply.vue'
import { ChangelogAvailability, type GetChangelogResponse } from '@/gen/wormation/v1/system_pb'

const controller = new AbortController()
const history = shallowRef<GetChangelogResponse>()
const error = ref('')
const query = ref('')
const category = ref('')
const categories = computed(() => [...new Set(history.value?.releases.flatMap(r => r.sections.map(s => s.title)))])
const releases = computed(() => {
  const search = query.value.toLowerCase().trim()
  const matches = (value: string) => value.toLowerCase().includes(search)
  return history.value?.releases.flatMap(r => {
    const entire = matches(`v${r.version}`)
    const summary = !category.value && (entire || matches(r.summary ?? '')) ? r.summary : undefined
    const sections = r.sections.flatMap(s => {
      if (category.value && s.title !== category.value) return []
      if (entire || matches(s.title)) return [s]
      const items = s.items.filter(matches)
      return items.length ? [{ ...s, items }] : []
    })
    return sections.length || summary || (entire && !category.value) ? [{ ...r, sections, summary }] : []
  }) ?? []
})

async function load() {
  error.value = ''
  try {
    history.value = await systemClient.getChangelog({}, { signal: controller.signal, timeoutMs: 8000 })
  } catch (reason) {
    if (!controller.signal.aborted) error.value = errorMessage(reason)
  }
}
onMounted(load)
onUnmounted(() => controller.abort())
</script>

<template>
  <section class="mx-auto max-w-5xl space-y-5 p-5">
    <h1 class="text-2xl font-semibold">
      Changelog
    </h1>
    <div
      v-if="error"
      role="alert"
      class="flex items-center gap-3 text-destructive"
    >
      {{ error }}
      <Button
        variant="outline"
        @click="load"
      >
        Retry
      </Button>
    </div>
    <p
      v-else-if="!history"
      role="status"
    >
      Loading release history…
    </p>
    <template v-else>
      <div class="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
        <span>Wormation v{{ history.installedVersion }}</span>
        <code
          v-if="history.buildCommit"
          :title="history.buildCommit"
        >{{ history.buildCommit.slice(0, 12) }}</code>
        <span>{{ history.releases.length }} included releases</span>
        <RouterLink
          to="/licenses"
          class="underline"
        >Open-source licenses</RouterLink>
      </div>
      <p v-if="history.availability === ChangelogAvailability.UNAVAILABLE">
        Changelog data is unavailable in this build.
      </p>
      <template v-else>
        <p
          v-if="history.availability === ChangelogAvailability.PARTIAL"
          class="rounded-md bg-muted p-3"
          role="status"
        >
          No dedicated entry exists for this version. Showing earlier releases.
        </p>
        <Input
          v-model="query"
          type="search"
          aria-label="Search changelog"
          placeholder="Search versions, categories and changes"
        />
        <div class="flex flex-wrap gap-2">
          <Button
            v-for="name in ['', ...categories]"
            :key="name"
            size="sm"
            :variant="category === name ? 'default' : 'outline'"
            :aria-pressed="category === name"
            @click="category = name"
          >
            {{ name || 'All' }}
          </Button>
        </div>
        <p
          v-if="!releases.length"
          role="status"
        >
          No matching changelog entries.
        </p>
        <article
          v-for="release in releases"
          :key="release.version"
          class="rounded-lg border"
        >
          <header class="flex flex-wrap items-center gap-3 bg-muted/40 px-4 py-3">
            <h2 class="font-semibold">
              v{{ release.version }}
            </h2>
            <Badge v-if="release.isCurrent">
              Installed
            </Badge>
            <Badge
              v-if="release.yanked"
              variant="destructive"
            >
              Yanked
            </Badge>
            <time
              v-if="release.releaseDate"
              :datetime="release.releaseDate"
              class="text-sm text-muted-foreground"
            >{{ release.releaseDate }}</time>
            <a
              v-if="release.compareUrl?.startsWith('https://')"
              :href="release.compareUrl"
              target="_blank"
              rel="noopener noreferrer"
              class="ml-auto text-sm underline"
            >Compare</a>
          </header>
          <div class="space-y-4 p-4">
            <WorkflowChatReply
              v-if="release.summary"
              :text="release.summary"
            />
            <div
              v-for="section in release.sections"
              :key="section.title"
            >
              <h3 class="mb-1 font-medium">
                {{ section.title }}
              </h3>
              <ul class="list-disc space-y-1 pl-5">
                <li
                  v-for="(item, index) in section.items"
                  :key="index"
                >
                  <WorkflowChatReply :text="item" />
                </li>
              </ul>
            </div>
          </div>
        </article>
      </template>
    </template>
  </section>
</template>
