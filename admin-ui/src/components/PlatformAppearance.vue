<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, watch, watchEffect } from 'vue'
import { toast } from 'vue-sonner'

import { errorMessage, systemClient } from '@/api/client'
import { radiusRem, type CornerRadius } from '@/appearance/preferences'
import CornerRadiusSelect from '@/components/CornerRadiusSelect.vue'
import CustomColorSchemes from './CustomColorSchemes.vue'
import InstanceLogoSettings from '@/components/InstanceLogoSettings.vue'
import SchemeSelect from '@/components/SchemeSelect.vue'
import { Button } from '@/components/ui/button'
import { useAppearanceStore } from '@/stores/appearance'

const appearance = useAppearanceStore()
const draft = ref(appearance.defaults)
const loading = ref(true)
const saving = ref(false)
const loadError = ref('')
const saveError = ref('')
const previewMode = ref<'light' | 'dark'>()
const dirty = computed(() => draft.value.light.id !== appearance.defaults.light.id
  || draft.value.dark.id !== appearance.defaults.dark.id
  || draft.value.radius !== appearance.defaults.radius)

watchEffect(() => {
  appearance.platformPreview = dirty.value ? {
    mode: previewMode.value ?? appearance.preferences.mode,
    lightScheme: draft.value.light.id,
    darkScheme: draft.value.dark.id,
    radius: draft.value.radius,
  } : undefined
})

function selectScheme(mode: 'light' | 'dark', value: string | undefined) {
  const schemes = mode === 'light' ? appearance.lightSchemes : appearance.darkSchemes
  const scheme = schemes.find(({ id }) => id === value)
  if (!scheme) return
  draft.value = { ...draft.value, [mode]: scheme }
  saveError.value = ''
  previewMode.value = dirty.value ? mode : undefined
}

function selectRadius(radius?: CornerRadius) {
  if (radius === undefined) return
  draft.value = { ...draft.value, radius }
  saveError.value = ''
  if (!dirty.value) previewMode.value = undefined
}

function reset() {
  draft.value = appearance.defaults
  saveError.value = ''
  previewMode.value = undefined
}

onScopeDispose(() => {
  appearance.platformPreview = undefined
})

async function load() {
  loading.value = true
  loadError.value = ''
  try {
    await appearance.loadDefaults()
    draft.value = appearance.defaults
  } catch (error) {
    loadError.value = errorMessage(error)
  } finally {
    loading.value = false
  }
}

async function save() {
  if (saving.value || !dirty.value) return
  saving.value = true
  saveError.value = ''
  try {
    const result = await systemClient.setAppearanceDefaults({
      defaults: {
        lightScheme: draft.value.light.code ?? 1,
        lightCustomSchemeId: draft.value.light.customId,
        darkScheme: draft.value.dark.code ?? 1,
        darkCustomSchemeId: draft.value.dark.customId,
        cornerRadiusPx: draft.value.radius,
      },
    })
    if (!result.defaults) throw new Error('The server did not return the saved defaults.')
    appearance.setDefaults(result.defaults)
    reset()
    toast.success('Platform appearance defaults saved')
  } catch (error) {
    saveError.value = errorMessage(error)
  } finally {
    saving.value = false
  }
}

watch(() => appearance.defaults, reset)
onMounted(load)
</script>

<template>
  <div class="overflow-clip rounded-lg border">
    <div
      v-if="loading"
      class="p-4 text-sm text-muted-foreground"
      role="status"
    >
      Loading appearance defaults…
    </div>
    <div
      v-else-if="loadError"
      class="space-y-3 p-4"
    >
      <p
        class="text-sm text-destructive"
        role="alert"
      >
        Could not load appearance defaults. {{ loadError }}
      </p>
      <Button
        variant="outline"
        size="sm"
        @click="load"
      >
        Retry
      </Button>
    </div>
    <form
      v-else
      aria-labelledby="color-schemes-title"
      class="grid gap-4 p-4"
      @submit.prevent="save"
    >
      <div>
        <h2
          id="color-schemes-title"
          class="font-semibold"
        >
          Color schemes and corners
        </h2>
        <p class="mt-1 text-sm text-muted-foreground">
          These defaults apply at sign-in and in browsers that follow platform settings.
        </p>
      </div>
      <div class="grid gap-4 sm:grid-cols-2">
        <SchemeSelect
          :model-value="draft.light.id"
          label="Default light scheme"
          :schemes="appearance.lightSchemes"
          :disabled="saving"
          @update:model-value="selectScheme('light', $event)"
        />
        <SchemeSelect
          :model-value="draft.dark.id"
          label="Default dark scheme"
          :schemes="appearance.darkSchemes"
          :disabled="saving"
          @update:model-value="selectScheme('dark', $event)"
        />
        <CornerRadiusSelect
          label="Default corner radius"
          :model-value="draft.radius"
          :disabled="saving"
          @update:model-value="selectRadius"
        />
      </div>
      <p
        v-if="saveError"
        class="text-sm text-destructive"
        role="alert"
      >
        {{ saveError }}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          type="submit"
          :disabled="saving || !dirty"
        >
          {{ saving ? 'Saving…' : 'Save platform defaults' }}
        </Button>
        <Button
          v-if="dirty"
          type="button"
          variant="outline"
          :disabled="saving"
          @click="reset"
        >
          Discard changes
        </Button>
        <span
          v-if="dirty"
          role="status"
          class="text-sm text-muted-foreground"
        >
          Previewing {{ appearance.resolved.scheme.label }} ({{ appearance.resolved.mode }}) with {{ radiusRem(draft.radius) }} corners in this tab only.
        </span>
      </div>
    </form>
    <CustomColorSchemes v-if="!loading && !loadError" />
    <InstanceLogoSettings
      v-if="!loading && !loadError"
      :schemes="draft"
    />
  </div>
</template>
