<script setup lang="ts">
import { create } from '@bufbuild/protobuf'
import { EmptySchema } from '@bufbuild/protobuf/wkt'
import { useObjectUrl } from '@vueuse/core'
import { computed, nextTick, ref, shallowReactive, shallowRef, useTemplateRef } from 'vue'
import { toast } from 'vue-sonner'

import { errorMessage, systemClient } from '@/api/client'
import AppLogo from '@/components/AppLogo.vue'
import InstanceLogoResizeDialog from '@/components/InstanceLogoResizeDialog.vue'
import { Button } from '@/components/ui/button'
import { InstanceLogoVariant, type SetInstanceLogoRequest } from '@/gen/wormation/v1/system_pb'
import { useAppearanceStore } from '@/stores/appearance'

const modes = ['light', 'dark'] as const
type Mode = typeof modes[number]
const appearance = useAppearanceStore()
const form = useTemplateRef<HTMLFormElement>('form')
const source = shallowRef<{ mode: Mode; file: File }>()
const staged = shallowReactive<Partial<Record<Mode, Blob>>>({})
const previews = { light: useObjectUrl(() => staged.light), dark: useObjectUrl(() => staged.dark) }
const pending = computed(() => modes.some(mode => staged[mode]))
const saving = ref(false)
const error = ref('')

function saved(mode: Mode) {
  return mode === 'light' ? appearance.lightLogoSrc : appearance.darkLogoSrc
}

function status(mode: Mode) {
  const other = mode === 'light' ? 'dark' : 'light'
  if (staged[mode]) return 'Ready to save'
  if (saved(mode)) return `Custom ${mode} logo`
  return saved(other) ? `Using ${other} logo` : 'Using default logo'
}

function selectFile(mode: Mode, event: Event) {
  const input = event.target
  if (!(input instanceof HTMLInputElement)) return
  const file = input.files?.[0]
  if (!file) return
  input.value = ''
  error.value = ''
  if (!file.size || file.size > 20 * 1024 * 1024) {
    error.value = 'Choose a nonempty image up to 20 MiB.'
  } else if (file.type && !['image/png', 'image/jpeg', 'image/webp'].includes(file.type)) {
    error.value = 'Choose a PNG, JPEG, or WebP image.'
  } else {
    source.value = { mode, file }
  }
}

async function finishResize(logo?: Blob) {
  if (!source.value) return
  const { mode } = source.value
  if (logo) staged[mode] = logo
  source.value = undefined
  await nextTick()
  form.value?.querySelector<HTMLButtonElement>(`#choose-${mode}`)?.focus()
}

async function save(reset?: Mode | 'all') {
  if (saving.value) return
  saving.value = true
  error.value = ''
  try {
    for (const mode of modes) {
      if (reset && reset !== 'all' && reset !== mode) continue
      const upload = reset ? undefined : staged[mode]
      if (!upload && (!reset || !saved(mode))) continue
      try {
        const change: SetInstanceLogoRequest['change'] = upload
          ? { case: 'upload', value: new Uint8Array(await upload.arrayBuffer()) }
          : { case: 'reset', value: create(EmptySchema) }
        const variant = mode === 'light' ? InstanceLogoVariant.LIGHT : InstanceLogoVariant.DARK
        const result = await systemClient.setInstanceLogo({ variant, change }, { timeoutMs: 10_000 })
        if (upload && !(mode === 'light' ? result.logo : result.darkLogo)) throw Error('The server did not return the saved logo.')
        appearance.setLogos(result.logo, result.darkLogo)
        delete staged[mode]
      } catch (failure) {
        error.value = `Could not ${reset ? 'reset' : 'save'} the ${mode} logo: ${errorMessage(failure)}`
        return
      }
    }
    if (reset === 'all') {
      delete staged.light
      delete staged.dark
    }
    toast.success(reset ? 'Logo reset' : 'Instance logos saved')
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <form
    ref="form"
    class="grid gap-4 border-t p-4"
    aria-labelledby="instance-logo-title"
    :aria-busy="saving"
    @submit.prevent="save()"
  >
    <div>
      <h2
        id="instance-logo-title"
        class="font-semibold"
      >
        Instance logos
      </h2>
      <p class="mt-1 text-sm text-muted-foreground">
        These logos appear in the header, on sign-in, and on invitations for every tenant.
      </p>
    </div>
    <div class="grid gap-4 sm:grid-cols-2">
      <fieldset
        v-for="mode in modes"
        :key="mode"
        class="grid min-w-0 gap-2"
        :disabled="saving"
      >
        <legend class="mb-2 text-sm font-medium">
          {{ mode === 'light' ? 'Light' : 'Dark' }} mode logo
        </legend>
        <div
          :data-scheme="appearance.defaults[mode].id"
          class="flex min-h-20 items-center justify-center rounded-md border bg-background px-4"
        >
          <img
            v-if="previews[mode].value"
            :src="previews[mode].value"
            class="max-h-10 max-w-full object-contain"
            :alt="`Selected ${mode} logo preview`"
          >
          <AppLogo
            v-else
            variant="full"
            :height="40"
            :theme="mode"
          />
        </div>
        <div class="flex min-h-8 items-center justify-between text-sm text-muted-foreground">
          <span role="status">{{ status(mode) }}</span>
          <Button
            v-if="staged[mode]"
            type="button"
            size="sm"
            variant="ghost"
            @click="delete staged[mode]"
          >
            Discard
          </Button>
        </div>
        <div class="flex flex-wrap gap-2">
          <input
            :id="`file-${mode}`"
            type="file"
            accept="image/png,image/jpeg,image/webp,.png,.jpg,.jpeg,.webp"
            hidden
            @change="selectFile(mode, $event)"
          >
          <Button
            :id="`choose-${mode}`"
            type="button"
            variant="outline"
            aria-describedby="instance-logo-hint"
            @click="form?.querySelector<HTMLInputElement>(`#file-${mode}`)?.click()"
          >
            Choose {{ mode }} logo…
          </Button>
          <Button
            type="button"
            variant="ghost"
            :disabled="!saved(mode)"
            @click="save(mode)"
          >
            Reset {{ mode }} logo
          </Button>
        </div>
      </fieldset>
    </div>
    <p
      id="instance-logo-hint"
      class="text-xs text-muted-foreground"
    >
      Choose a PNG, JPEG, or WebP up to 20 MiB. Each saved logo fits within 1024 × 1024 pixels and 512 KiB. If only one version is uploaded, it is used in both light and dark modes.
    </p>
    <p
      v-if="error"
      class="text-sm text-destructive"
      role="alert"
    >
      {{ error }}
    </p>
    <div class="flex flex-wrap gap-2">
      <Button
        type="submit"
        :disabled="saving || !pending"
      >
        Save logos
      </Button>
      <Button
        type="button"
        variant="outline"
        :disabled="saving || !appearance.hasCustomLogo"
        @click="save('all')"
      >
        Reset all to default
      </Button>
    </div>
  </form>
  <InstanceLogoResizeDialog
    v-if="source"
    :file="source.file"
    :variant="source.mode"
    :scheme-id="appearance.defaults[source.mode].id"
    @apply="finishResize"
    @close="finishResize()"
  />
</template>
