<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref } from 'vue'
import { toast } from 'vue-sonner'

import { errorMessage, systemClient } from '@/api/client'
import { darkSchemes, lightSchemes } from '@/appearance/schemes'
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
const dirty = computed(() => draft.value.light.id !== appearance.defaults.light.id || draft.value.dark.id !== appearance.defaults.dark.id)

function selectScheme(mode: 'light' | 'dark', value: string | undefined) {
  const schemes = mode === 'light' ? lightSchemes : darkSchemes
  const scheme = schemes.find(({ id }) => id === value)
  if (!scheme) return
  draft.value = { ...draft.value, [mode]: scheme }
  saveError.value = ''
  appearance.preview = dirty.value ? { mode, scheme } : undefined
}

function reset() {
  draft.value = appearance.defaults
  saveError.value = ''
  appearance.preview = undefined
}

onScopeDispose(() => {
  appearance.preview = undefined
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
      defaults: { lightScheme: draft.value.light.code, darkScheme: draft.value.dark.code },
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

onMounted(load)
</script>

<template>
  <div class="overflow-hidden rounded-lg border">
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
          Color schemes
        </h2>
        <p class="mt-1 text-sm text-muted-foreground">
          These color schemes are used at sign-in and by browsers that follow platform defaults.
        </p>
      </div>
      <div class="grid gap-4 sm:grid-cols-2">
        <SchemeSelect
          :model-value="draft.light.id"
          label="Default light scheme"
          :schemes="lightSchemes"
          :disabled="saving"
          @update:model-value="selectScheme('light', $event)"
        />
        <SchemeSelect
          :model-value="draft.dark.id"
          label="Default dark scheme"
          :schemes="darkSchemes"
          :disabled="saving"
          @update:model-value="selectScheme('dark', $event)"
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
          v-if="appearance.preview"
          role="status"
          class="text-sm text-muted-foreground"
        >
          Previewing {{ appearance.preview.scheme.label }} ({{ appearance.preview.mode }}) in this tab only.
        </span>
      </div>
    </form>
    <InstanceLogoSettings
      v-if="!loading && !loadError"
      :schemes="draft"
    />
  </div>
</template>
