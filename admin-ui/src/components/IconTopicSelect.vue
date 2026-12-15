<script setup lang="ts">
import { Check, ChevronDown, Search } from '@lucide/vue'
import {
  ComboboxAnchor, ComboboxContent, ComboboxEmpty, ComboboxInput, ComboboxItem,
  ComboboxItemIndicator, ComboboxPortal, ComboboxRoot, ComboboxTrigger, ComboboxViewport,
} from 'reka-ui'

import { Button } from '@/components/ui/button'

defineProps<{ topics: { value: string; label: string }[]; disabled?: boolean }>()
const topic = defineModel<string>({ required: true })
</script>

<template>
  <ComboboxRoot
    v-model="topic"
    :disabled="disabled"
    class="min-w-32 flex-1"
  >
    <ComboboxAnchor as-child>
      <ComboboxTrigger
        as-child
        tabindex="0"
        aria-label="Icon topic"
      >
        <Button
          type="button"
          variant="outline"
          size="sm"
          class="w-full justify-between font-normal"
        >
          <span class="truncate">{{ topics.find(item => item.value === topic)?.label }}</span>
          <ChevronDown class="opacity-50" />
        </Button>
      </ComboboxTrigger>
    </ComboboxAnchor>
    <ComboboxPortal>
      <ComboboxContent
        position="popper"
        :side-offset="4"
        class="z-50 max-h-(--reka-combobox-content-available-height) w-(--reka-combobox-trigger-width) overflow-hidden rounded-md border bg-popover text-popover-foreground shadow-md"
      >
        <div class="flex items-center gap-2 border-b px-3">
          <Search class="size-4 shrink-0 text-muted-foreground" />
          <ComboboxInput
            aria-label="Search topics"
            placeholder="Search topics…"
            :display-value="() => ''"
            class="h-9 w-full min-w-0 text-sm outline-none placeholder:text-muted-foreground"
          />
        </div>
        <ComboboxViewport class="max-h-60 p-1">
          <ComboboxEmpty class="p-2 text-sm text-muted-foreground">
            No matching topics.
          </ComboboxEmpty>
          <ComboboxItem
            v-for="item in topics"
            :key="item.value"
            :value="item.value"
            :text-value="item.label"
            class="flex cursor-default items-center justify-between gap-2 rounded-sm px-2 py-1.5 text-sm select-none data-highlighted:bg-accent data-highlighted:text-accent-foreground"
          >
            {{ item.label }}
            <ComboboxItemIndicator>
              <Check class="size-4" />
            </ComboboxItemIndicator>
          </ComboboxItem>
        </ComboboxViewport>
      </ComboboxContent>
    </ComboboxPortal>
  </ComboboxRoot>
</template>
