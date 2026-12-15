<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { toast } from 'vue-sonner'

import { errorMessage, systemClient } from '@/api/client'
import { darkSchemes, lightSchemes } from '@/appearance/schemes'
import InstanceLogoSettings from '@/components/InstanceLogoSettings.vue'
import SchemeSelect from '@/components/SchemeSelect.vue'
import { Button } from '@/components/ui/button'
import { useAppearanceStore } from '@/stores/appearance'

const appearance = useAppearanceStore()
const light = ref<string>()
const dark = ref<string>()
const loading = ref(true)
const saving = ref(false)
const loadError = ref('')
const saveError = ref('')
const dirty = computed(() => light.value !== appearance.defaults.light.id || dark.value !== appearance.defaults.dark.id)

async function load() {
  loading.value = true
  loadError.value = ''
  try {
    await appearance.loadDefaults()
    light.value = appearance.defaults.light.id
    dark.value = appearance.defaults.dark.id
  } catch (error) {
    loadError.value = errorMessage(error)
  } finally {
    loading.value = false
  }
}

async function save() {
  const lightScheme = lightSchemes.find(({ id }) => id === light.value)
  const darkScheme = darkSchemes.find(({ id }) => id === dark.value)
  if (!lightScheme || !darkScheme || saving.value || !dirty.value) return
  saving.value = true
  saveError.value = ''
  try {
    const result = await systemClient.setAppearanceDefaults({
      defaults: { lightScheme: lightScheme.code, darkScheme: darkScheme.code },
    })
    if (!result.defaults) throw new Error('The server did not return the saved defaults.')
    appearance.setDefaults(result.defaults)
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
          v-model="light"
          label="Default light scheme"
          :schemes="lightSchemes"
          :disabled="saving"
        />
        <SchemeSelect
          v-model="dark"
          label="Default dark scheme"
          :schemes="darkSchemes"
          :disabled="saving"
        />
      </div>
      <p
        v-if="saveError"
        class="text-sm text-destructive"
        role="alert"
      >
        {{ saveError }}
      </p>
      <div>
        <Button
          type="submit"
          :disabled="saving || !dirty"
        >
          {{ saving ? 'Saving…' : 'Save platform defaults' }}
        </Button>
      </div>
    </form>
    <InstanceLogoSettings v-if="!loading && !loadError" />
  </div>
</template>
