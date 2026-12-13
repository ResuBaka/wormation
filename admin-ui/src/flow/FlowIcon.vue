<script setup lang="ts">
import ResourceIcon from '@/components/ResourceIcon.vue'

defineProps<{ icon?: string }>()
</script>

<template>
  <ResourceIcon
    :icon="icon"
    fallback="workflow"
    class="text-muted-foreground"
  />
</template>
