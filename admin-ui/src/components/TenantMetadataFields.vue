<script setup lang="ts">
import { computed, ref } from 'vue'

import { teamClient } from '@/api/client'
import IconPicker from '@/components/IconPicker.vue'
import ResourceIcon from '@/components/ResourceIcon.vue'
import { Badge } from '@/components/ui/badge'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'

defineProps<{ disabled: boolean }>()
const description = defineModel<string>('description', { required: true })
const tags = defineModel<string[]>('tags', { required: true })
const icon = defineModel<string>('icon')
const picking = ref(false)
function togglePicker(event: Event) {
  picking.value = event.target instanceof HTMLDetailsElement && event.target.open
}
const text = computed({
  get: () => tags.value.join(','),
  set: (value: string) => { tags.value = value ? value.split(',') : [] },
})
const chips = computed(() => [...new Set(tags.value.map(t => t.trim().toLowerCase().replace(/\s+/g, ' ')).filter(Boolean))])
async function choices(signal: AbortSignal) {
  return (await teamClient.listTenantIconChoices({}, { signal })).iconChoices
}
</script>

<template>
  <div class="grid w-full gap-2">
    <Label for="tenant-description">Description ({{ [...description].length }}/500)</Label>
    <textarea
      id="tenant-description"
      v-model="description"
      rows="2"
      class="rounded-md border bg-background p-2 text-sm"
      :disabled="disabled"
    />
    <Label for="tenant-tags">Tags (up to 8, comma-separated)</Label>
    <Input
      id="tenant-tags"
      v-model="text"
      :disabled="disabled"
      placeholder="engineering, europe"
    />
    <div class="flex flex-wrap gap-1">
      <Badge
        v-for="tag in chips"
        :key="tag"
        variant="secondary"
        class="max-w-full wrap-anywhere whitespace-normal"
      >
        {{ tag }}
      </Badge>
    </div>
    <details @toggle="togglePicker">
      <summary class="cursor-pointer text-sm font-medium">
        <ResourceIcon :icon="icon" fallback="building-2" />
        Choose tenant icon
      </summary>
      <IconPicker
        v-if="picking"
        v-model="icon"
        label="Tenant icon"
        default-label="Default building"
        search-label="Search tenant icons"
        fallback="building-2"
        :load-choices="choices"
        :disabled="disabled"
      />
    </details>
  </div>
</template>
