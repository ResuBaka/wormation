<script setup lang="ts">
import { computed, onScopeDispose, ref, watch, watchEffect } from 'vue'
import { errorMessage, systemClient } from '@/api/client'
import { accents, core, downloadScheme, normalizeTokens, overrides, parseSchemeJson, type Draft } from '@/appearance/customSchemes'
import { presets, suggestContrastingForeground } from '@/appearance/presets'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { ColorSchemeMode } from '@/gen/wormation/v1/system_pb'
import { useAppearanceStore } from '@/stores/appearance'
import ColorTokenInput from './ColorTokenInput.vue'
import CustomColorSchemePreview from './CustomColorSchemePreview.vue'
import SchemeSelect from './SchemeSelect.vue'
import SegmentedControl from './SegmentedControl.vue'

const props = defineProps<{ initial: Draft; ai: boolean; startAi: boolean }>()
const emit = defineEmits<{ close: [] }>()
const appearance = useAppearanceStore()
const draft = ref(props.initial)
const preset = ref<string>()
const file = ref<HTMLInputElement>()
const whole = ref(false)
const saving = ref(false)
const prompt = ref('')
const refine = ref(!!draft.value.name)
const summary = ref('')
const error = ref('')
const request = ref<AbortController>()
const schemes = computed(() => draft.value.mode === 'light' ? appearance.lightSchemes : appearance.darkSchemes)
const mode = computed(() => draft.value.mode === 'light' ? ColorSchemeMode.LIGHT : ColorSchemeMode.DARK)
const tokens = computed(() => normalizeTokens(draft.value.tokens))
const valid = computed(() => !!tokens.value && !!draft.value.name.trim() && !/\p{Cc}/u.test(draft.value.name))
watchEffect(() => {
  appearance.setPreview(whole.value && tokens.value ? { mode: draft.value.mode, tokens: tokens.value } : null)
})
function cancel() {
  request.value?.abort()
  request.value = undefined
}
watch(() => props.ai, enabled => { if (!enabled) cancel() }, { flush: 'sync' })
onScopeDispose(() => { cancel(); appearance.setPreview(null) })

function seed(id?: string) {
  const choice = schemes.value.find(s => s.id === id)
  if (!choice) return
  const colors = normalizeTokens(choice.customId
    ? appearance.customSchemes.find(row => row.id === choice.customId)?.tokens : presets[choice.id])
  if (colors) {
    draft.value.tokens = colors
    preset.value = id
    summary.value = ''
  }
}
function changeMode(value: string) {
  if (!draft.value.id && (value === 'light' || value === 'dark') && draft.value.mode !== value) {
    draft.value.mode = value
    seed(`default-${value}`)
  }
}
async function load() {
  const input = file.value
  const selected = input?.files?.[0]
  if (!input || !selected) return
  input.value = ''
  try {
    if (selected.size > 65536) throw new Error('Choose a scheme smaller than 64 KiB.')
    const data = parseSchemeJson(await selected.text())
    if (draft.value.id && data.mode !== draft.value.mode) throw new Error('Choose a scheme of the same mode.')
    draft.value = { ...data, id: draft.value.id }
    preset.value = undefined
    summary.value = error.value = ''
  } catch (e) { error.value = errorMessage(e) }
}
async function generate() {
  const controller = new AbortController()
  request.value = controller
  error.value = ''
  try {
    const result = await systemClient.generateCustomColorScheme({
      mode: mode.value, prompt: prompt.value.trim(), baseTokens: refine.value ? tokens.value : undefined,
    }, { signal: controller.signal, timeoutMs: 80000 })
    if (controller.signal.aborted) return
    const colors = normalizeTokens(result.tokens)
    if (!colors) throw new Error('The assistant returned invalid colors.')
    draft.value.tokens = colors
    if (!draft.value.id && !draft.value.name.trim()) draft.value.name = result.suggestedName
    preset.value = undefined
    summary.value = result.summary
    refine.value = true
  } catch (e) {
    if (!controller.signal.aborted) error.value = errorMessage(e)
  } finally {
    if (!controller.signal.aborted) request.value = undefined
  }
}
async function save() {
  if (!valid.value || saving.value || request.value) return
  saving.value = true
  error.value = ''
  try {
    const values = { name: draft.value.name.trim(), tokens: tokens.value }
    const result = draft.value.id
      ? await systemClient.updateCustomColorScheme({ ...values, id: draft.value.id })
      : await systemClient.createCustomColorScheme({ ...values, mode: mode.value })
    if (!result.scheme) throw new Error('Missing saved scheme.')
    appearance.upsertCustomScheme(result.scheme)
    emit('close')
  } catch (e) { error.value = errorMessage(e) } finally { saving.value = false }
}
</script>

<template>
  <div class="grid items-start gap-6 lg:grid-cols-2">
    <div class="grid gap-4">
      <fieldset
        :disabled="saving || !!request"
        class="grid gap-3"
      >
        <label class="grid gap-1">Scheme name<Input
          v-model="draft.name"
          maxlength="60"
          placeholder="e.g. Forest"
        /></label>
        <div class="flex items-center justify-between">
          Mode
          <strong
            v-if="draft.id"
            class="capitalize"
          >{{ draft.mode }}</strong>
          <SegmentedControl
            v-else
            :model-value="draft.mode"
            :options="[{value:'light',label:'Light'}, {value:'dark',label:'Dark'}]"
            @update:model-value="changeMode"
          />
        </div>
        <SchemeSelect
          label="Start from preset"
          :schemes="schemes"
          :model-value="preset"
          @update:model-value="seed"
        />
        <div class="flex gap-2">
          <Button
            variant="outline"
            size="sm"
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
          <Button
            variant="outline"
            size="sm"
            :disabled="!valid"
            @click="downloadScheme(draft)"
          >
            Export JSON
          </Button>
        </div>
      </fieldset>
      <details
        v-if="ai"
        :open="startAi"
        class="rounded-md border p-3"
      >
        <summary class="cursor-pointer font-semibold">
          Generate with AI
        </summary>
        <div class="mt-2 grid gap-2">
          <textarea
            v-model="prompt"
            aria-label="Palette description"
            maxlength="1000"
            class="rounded border bg-background p-2"
            placeholder="Warm Nordic forest with emerald buttons and high-contrast text"
          />
          <label><input
            v-model="refine"
            type="checkbox"
          > Refine current colors</label>
          <p class="text-xs text-muted-foreground">
            Uses the active tenant's Flow assistant. Sends only your prompt, target mode, and (when refining) the current hex colors.
          </p>
          <Button
            v-if="request"
            variant="outline"
            @click="cancel"
          >
            Generating… Cancel
          </Button>
          <Button
            v-else
            :disabled="saving || !prompt.trim() || (refine && !tokens)"
            @click="generate"
          >
            Generate
          </Button>
          <p
            v-if="summary"
            role="status"
          >
            {{ summary }} <button
              class="underline"
              @click="summary = ''"
            >
              Dismiss
            </button>
          </p>
        </div>
      </details>
      <p
        v-if="error"
        role="alert"
        class="text-destructive"
      >
        {{ error }}
      </p>
      <fieldset
        :disabled="saving || !!request"
        class="grid gap-2"
      >
        <legend class="mb-2 font-semibold">
          Core colors
        </legend>
        <ColorTokenInput
          v-for="(label, key) in core"
          :key="key"
          v-model="draft.tokens[key]"
          :label="label"
        />
        <Button
          size="sm"
          variant="outline"
          class="justify-self-end"
          :disabled="!tokens"
          @click="draft.tokens.primaryForeground = suggestContrastingForeground(draft.tokens.primary)"
        >
          Auto contrast
        </Button>
        <details>
          <summary class="cursor-pointer py-2 font-medium">
            Status, syntax &amp; advanced overrides
          </summary>
          <div class="grid gap-2">
            <ColorTokenInput
              v-for="(label, key) in accents"
              :key="key"
              v-model="draft.tokens[key]"
              :label="label"
            />
            <ColorTokenInput
              v-for="(label, key) in overrides"
              :key="key"
              v-model="draft.tokens[key]"
              :label="label"
              optional
            />
          </div>
        </details>
      </fieldset>
      <div class="flex gap-2">
        <Button
          :disabled="saving || !!request || !valid"
          @click="save"
        >
          Save scheme
        </Button>
        <Button
          variant="outline"
          :disabled="saving"
          @click="emit('close')"
        >
          Cancel
        </Button>
      </div>
    </div>
    <div class="grid gap-3 lg:sticky lg:top-4">
      <label><input
        v-model="whole"
        aria-label="Preview on whole app"
        type="checkbox"
      > Preview on whole app</label>
      <CustomColorSchemePreview
        v-if="tokens"
        :tokens="tokens"
        :mode="draft.mode"
      />
      <p v-else>
        Enter valid hex colors to resume the preview.
      </p>
    </div>
  </div>
</template>
