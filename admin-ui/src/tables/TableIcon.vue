<script setup lang="ts">
import { Table2 } from '@lucide/vue'
import { computed } from 'vue'

import { findNodeIcon } from '@/lib/icons'

const props = defineProps<{ icon?: string }>()
const glyph = computed(() => findNodeIcon(props.icon))
</script>

<template>
  <component
    :is="glyph ?? Table2"
    :data-table-icon="glyph ? icon : 'table-2'"
    aria-hidden="true"
  />
</template>
