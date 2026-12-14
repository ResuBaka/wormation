<script setup lang="ts">
import { X } from '@lucide/vue'
import { ref } from 'vue'

import { Button } from '@/components/ui/button'

const dismissed = ref(false)
</script>

<template>
  <div
    v-if="!dismissed"
    class="relative mx-3 my-2 md:mx-5"
  >
    <slot />
    <Button
      variant="ghost"
      size="icon-sm"
      class="absolute top-1 right-1"
      aria-label="Dismiss error"
      title="Dismiss error"
      @click="dismissed = true"
    >
      <X />
    </Button>
  </div>
</template>
