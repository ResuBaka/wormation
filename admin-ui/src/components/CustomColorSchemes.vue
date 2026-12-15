<script setup lang="ts">
import { ref, watch } from 'vue'
import { assistantClient, errorMessage, systemClient } from '@/api/client'
import { customSchemeDomId, downloadScheme, normalizeTokens, parseSchemeJson, type Draft } from '@/appearance/customSchemes'
import { presets } from '@/appearance/presets'
import { Button } from '@/components/ui/button'
import { useConfirm } from '@/composables/useConfirm'
import { ColorSchemeMode, type CustomColorScheme } from '@/gen/wormation/v1/system_pb'
import { useAppearanceStore } from '@/stores/appearance'
import { useAuthStore } from '@/stores/auth'
import CustomColorSchemeEditor from './CustomColorSchemeEditor.vue'

const appearance = useAppearanceStore()
const auth = useAuthStore()
const confirm = useConfirm()
const draft = ref<Draft>()
const ai = ref(false)
const startAI = ref(false)
const file = ref<HTMLInputElement>()
const error = ref('')
watch(() => auth.user?.tenantId, async (_, __, cleanup) => {
  ai.value = false
  const controller = new AbortController()
  cleanup(() => controller.abort())
  try {
    const { settings } = await assistantClient.getAssistantSettings({}, { signal: controller.signal })
    if (!controller.signal.aborted) ai.value = settings?.enabled === true
  } catch { /* Optional tenant feature. */ }
}, { immediate: true })

function fromRow(row: CustomColorScheme): Draft {
  const tokens = normalizeTokens(row.tokens)
  if (!tokens) throw new Error('Invalid colors')
  return { id: row.id, name: row.name, tokens, mode: row.mode === ColorSchemeMode.DARK ? 'dark' : 'light' }
}
function start(generate = false) {
  error.value = ''
  startAI.value = generate
  const tokens = normalizeTokens(presets['default-light'])
  if (tokens) draft.value = { name: '', mode: 'light', tokens }
}
async function load() {
  const input = file.value
  const selected = input?.files?.[0]
  if (!input || !selected) return
  input.value = ''
  try {
    if (selected.size > 65536) throw new Error('Choose a scheme smaller than 64 KiB.')
    draft.value = parseSchemeJson(await selected.text())
    error.value = ''
  } catch (e) { error.value = errorMessage(e) }
}
function isDefault(row: CustomColorScheme) {
  return [appearance.defaults.light, appearance.defaults.dark].some(s => s.customId === row.id)
}
async function remove(row: CustomColorScheme) {
  if (!await confirm({
    title: `Delete ${row.name}?`,
    confirmLabel: 'Delete',
    destructive: true,
    message: isDefault(row) ? `The ${fromRow(row).mode} platform default will revert to Default for everyone.` : 'Browsers using this scheme will follow the platform default.',
  })) return
  try {
    const { defaults } = await systemClient.deleteCustomColorScheme({ id: row.id })
    if (!defaults) throw new Error('Missing updated defaults.')
    appearance.removeCustomScheme(row.id, defaults)
    error.value = ''
  } catch (e) { error.value = errorMessage(e) }
}
</script>

<template>
  <section class="grid gap-4 border-t p-4 text-sm">
    <div>
      <h2 class="text-base font-semibold">
        Custom color schemes
      </h2>
      <p class="text-muted-foreground">
        Saved schemes are available across all tenants, including on the sign-in page.
      </p>
    </div>
    <CustomColorSchemeEditor
      v-if="draft"
      :initial="draft"
      :ai="ai"
      :start-ai="startAI"
      @close="draft = undefined; startAI = false"
    />
    <template v-else>
      <div class="flex flex-wrap gap-2">
        <Button
          :disabled="appearance.customSchemes.length >= 50"
          @click="start()"
        >
          New color scheme
        </Button>
        <Button
          v-if="ai"
          variant="outline"
          :disabled="appearance.customSchemes.length >= 50"
          @click="start(true)"
        >
          Generate with AI
        </Button>
        <Button
          variant="outline"
          :disabled="appearance.customSchemes.length >= 50"
          @click="file?.click()"
        >
          Import JSON
        </Button>
        <input
          ref="file"
          hidden
          type="file"
          accept=".json"
          @change="load"
        >
      </div>
      <p v-if="appearance.customSchemes.length >= 50">
        Limit of 50 schemes reached. Delete a scheme before adding another.
      </p>
      <p
        v-if="error"
        role="alert"
        class="text-destructive"
      >
        {{ error }}
      </p>
      <div
        v-for="row in appearance.customSchemes"
        :key="row.id"
        class="flex flex-wrap items-center gap-2 border-t pt-3"
      >
        <span
          class="rounded border bg-background px-2 text-foreground"
          :data-scheme="customSchemeDomId(row.id)"
        >Aa <span class="text-primary">●</span></span>
        <strong class="break-all">{{ row.name }}</strong>
        <span class="rounded bg-muted px-2 text-xs">{{ row.mode === ColorSchemeMode.LIGHT ? 'Light' : 'Dark' }}</span>
        <span
          v-if="isDefault(row)"
          class="text-xs text-primary-text"
        >Platform default</span>
        <div class="ml-auto flex flex-wrap">
          <Button
            size="sm"
            variant="ghost"
            @click="draft = fromRow(row)"
          >
            Edit
          </Button>
          <Button
            size="sm"
            variant="ghost"
            :disabled="appearance.customSchemes.length >= 50"
            @click="draft = { ...fromRow(row), id: undefined, name: row.name.slice(0, 55) + ' copy' }"
          >
            Duplicate
          </Button>
          <Button
            size="sm"
            variant="ghost"
            @click="downloadScheme(fromRow(row))"
          >
            Export JSON
          </Button>
          <Button
            size="sm"
            variant="ghost"
            class="text-destructive"
            @click="remove(row)"
          >
            Delete
          </Button>
        </div>
      </div>
    </template>
  </section>
</template>
