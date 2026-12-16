<script setup lang="ts">
import EnvironmentVariables from '@/components/EnvironmentVariables.vue'
import WorkflowVariables from '@/components/WorkflowVariables.vue'
</script>

<template>
  <section class="mx-auto max-w-5xl space-y-6 p-5">
    <header>
      <h1 class="text-2xl font-semibold">
        Environment variables
      </h1>
      <p class="mt-1 text-sm text-muted-foreground">
        Manage non-secret JSON values for this tenant. Use <code>$vars</code> in expressions and store secrets in
        <RouterLink
          to="/credentials"
          class="text-primary-text underline underline-offset-2"
        >Credentials</RouterLink>.
        Changes apply to future runs; queued and running executions keep their original values.
      </p>
    </header>
    <div class="flex flex-wrap items-center gap-3 rounded-lg border p-3">
      <WorkflowVariables tenant />
      <p class="text-sm">
        Tenant values can change while a run is running. Environment variables below are fixed when a run starts.
      </p>
    </div>
    <EnvironmentVariables editable />
  </section>
</template>
