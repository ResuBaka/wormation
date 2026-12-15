<script setup lang="ts">
import { CircleCheck, CirclePause, Download } from '@lucide/vue'
import { Badge } from '@/components/ui/badge'

defineProps<{ state: 'Installed' | 'Not installed' | 'Enabled' | 'Disabled' }>()

const states = {
  Installed: { icon: CircleCheck, color: 'bg-emerald-500/10 text-emerald-800 dark:text-emerald-300' },
  'Not installed': { icon: Download, color: 'bg-sky-500/10 text-sky-800 dark:text-sky-300' },
  Enabled: { icon: CircleCheck, color: 'bg-emerald-500/10 text-emerald-800 dark:text-emerald-300' },
  Disabled: { icon: CirclePause, color: 'bg-muted text-muted-foreground' },
}
</script>

<template>
  <Badge
    variant="outline"
    class="border-transparent"
    :class="states[state].color"
  >
    <component
      :is="states[state].icon"
      aria-hidden="true"
    />
    {{ state }}
  </Badge>
</template>
