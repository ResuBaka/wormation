<script setup lang="ts">
import { Download } from '@lucide/vue'
import { computed, onMounted, ref, shallowRef } from 'vue'

import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import GuideLink from '@/help/GuideLink.vue'
import { parseNotices } from '@/lib/licenses'
import { useAuthStore } from '@/stores/auth'

const auth = useAuthStore()
const manifest = shallowRef<ReturnType<typeof parseNotices> | 'error'>()
const query = ref('')
const scope = ref('')
const license = ref('')
const scopes: Record<string, string> = { 'admin-ui': 'Admin UI', server: 'Server', worker: 'Worker', 'code-wasm': 'Code runtime (WASM)', asset: 'Icons & Assets' }
const components = computed(() => manifest.value && manifest.value !== 'error' ? manifest.value.components : [])
const licenses = computed(() => [...new Set(components.value.map(c => c.license))].sort())
const matches = computed(() => components.value.filter(c =>
  (!license.value || c.license === license.value)
  && (!scope.value || (scope.value === 'asset' ? c.asset : c.scopes.includes(scope.value)))
  && c.search.includes(query.value.trim().toLowerCase())))
const expanded = ref(new Set<string>())
function toggle(id: string, event: Event) {
  if (event.target instanceof HTMLDetailsElement && event.target.open) expanded.value.add(id)
  else expanded.value.delete(id)
}
onMounted(async () => {
  try {
    const response = await fetch('/licenses/third-party-licenses.json')
    if (!response.ok) throw Error('Not available')
    manifest.value = parseNotices(await response.json())
  } catch {
    manifest.value = 'error'
  }
})
</script>

<template>
  <div class="h-full overflow-auto">
    <section class="mx-auto max-w-6xl space-y-5 px-5 py-8 text-sm">
      <div
        v-if="!auth.loggedIn"
        class="flex items-center justify-between"
      >
        <RouterLink
          to="/login"
          class="underline"
        >Sign in</RouterLink>
        <GuideLink />
      </div>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-semibold">
          Open-source licenses
        </h1>
        <Button
          as="a"
          variant="outline"
          href="/licenses/THIRD_PARTY_LICENSES.txt"
          download
        >
          <Download /> Download full text
        </Button>
      </div>
      <p
        v-if="manifest === 'error'"
        role="alert"
      >
        Notices unavailable. In a development checkout, run <code>just licenses-generate</code> and reload.
      </p>
      <p
        v-else-if="!manifest"
        role="status"
      >
        Loading notices…
      </p>
      <template v-else>
        <p>Wormation {{ manifest.version }} is licensed under MIT. Container OS package licenses are recorded separately in each image.</p>
        <div class="grid gap-3 md:grid-cols-3">
          <Input
            v-model="query"
            type="search"
            aria-label="Search components"
            placeholder="Name, license or copyright holder"
          />
          <select
            v-model="scope"
            aria-label="Component scope"
            class="min-w-0 rounded-md border bg-background p-2"
          >
            <option value="">
              All scopes
            </option>
            <option
              v-for="(label, key) in scopes"
              :key="key"
              :value="key"
            >
              {{ label }}
            </option>
          </select>
          <select
            v-model="license"
            aria-label="License SPDX"
            class="min-w-0 rounded-md border bg-background p-2"
          >
            <option value="">
              All licenses
            </option>
            <option
              v-for="item in licenses"
              :key="item"
            >
              {{ item }}
            </option>
          </select>
        </div>
        <p
          role="status"
          class="text-muted-foreground"
        >
          {{ matches.length }} components
        </p>
        <div class="divide-y border-y">
          <details
            v-for="c in matches"
            :key="c.id"
            @toggle="toggle(c.id, $event)"
          >
            <summary class="cursor-pointer py-3 hover:bg-muted">
              <span class="inline-grid w-[94%] gap-2 align-top break-words md:grid-cols-4">
                <span class="font-medium">{{ c.name }} <span class="font-mono text-xs">{{ c.version }}</span></span>
                <span>{{ c.license }}</span>
                <span>{{ c.scopes.map(s => scopes[s]).join(', ') }}</span>
                <span class="text-muted-foreground">{{ c.authors }}</span>
              </span>
            </summary>
            <div
              v-if="expanded.has(c.id)"
              class="space-y-3 bg-muted p-4 break-words"
            >
              <a
                v-if="c.repository"
                :href="c.repository"
                class="underline"
              >{{ c.repository }}</a>
              <p v-if="c.notes">
                {{ c.notes }}
              </p>
              <pre
                v-if="c.notice"
                class="whitespace-pre-wrap"
              >{{ c.notice }}</pre>
              <pre class="whitespace-pre-wrap">{{ c.text }}</pre>
            </div>
          </details>
        </div>
      </template>
    </section>
  </div>
</template>
