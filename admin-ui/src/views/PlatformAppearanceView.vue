<script setup lang="ts">
import PlatformAppearance from '@/components/PlatformAppearance.vue'
</script>

<template>
  <section
    aria-labelledby="platform-appearance-title"
    class="mx-auto max-w-5xl space-y-5 p-5"
  >
    <header>
      <h1
        id="platform-appearance-title"
        class="text-2xl font-semibold"
      >
        Platform appearance
      </h1>
      <p class="mt-1 max-w-prose text-sm text-muted-foreground">
        Set the color schemes, corner radius and logos for this installation.
      </p>
    </header>

    <PlatformAppearance />
  </section>
</template>
