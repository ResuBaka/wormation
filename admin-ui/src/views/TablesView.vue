<script setup lang="ts">
import { Plus } from '@lucide/vue'
import { create } from '@bufbuild/protobuf'
import { ref, watch } from 'vue'
import { useRouter } from 'vue-router'

import { errorMessage, tableClient } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { registerQuickActions } from '@/composables/useQuickActions'
import { CreateInternalTableSchema, type InternalTable } from '@/gen/wormation/v1/table_pb'
import { useAuthStore } from '@/stores/auth'
import TableIcon from '@/tables/TableIcon.vue'
import TableIconPicker from '@/tables/TableIconPicker.vue'

const auth = useAuthStore()
const router = useRouter()
const tables = ref<InternalTable[]>([])
const search = ref('')
const error = ref('')
const loading = ref(false)
const creating = ref(false)
const saving = ref(false)
const name = ref('')
const icon = ref<string>()
const iconChoices = ref<string[]>([])
const createError = ref('')

function openCreate() {
  name.value = ''
  icon.value = undefined
  createError.value = ''
  creating.value = true
}

registerQuickActions('Table list actions', [
  { id: 'new-table', label: 'New table', available: () => auth.administrator, run: openCreate },
])

watch([search, () => auth.user?.tenantId], async (_, __, onCleanup) => {
  const abort = new AbortController()
  onCleanup(() => abort.abort())
  loading.value = true
  error.value = ''
  try {
    const response = await tableClient.listTables({ search: search.value }, { signal: abort.signal })
    if (!abort.signal.aborted) {
      tables.value = response.tables
      iconChoices.value = response.iconChoices
    }
  } catch (failure) {
    if (!abort.signal.aborted) error.value = errorMessage(failure)
  } finally {
    if (!abort.signal.aborted) loading.value = false
  }
}, { immediate: true })

async function createTable() {
  saving.value = true
  createError.value = ''
  try {
    const { schema } = await tableClient.editTable({
      change: { case: 'createTable', value: create(CreateInternalTableSchema, { name: name.value, icon: icon.value }) },
    })
    if (schema?.table) {
      creating.value = false
      await router.push({ name: 'internal-table', params: { id: schema.table.id } })
    }
  } catch (failure) {
    createError.value = errorMessage(failure)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <section class="space-y-4 p-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h1 class="text-2xl font-semibold">
          Tables
        </h1>
        <p class="text-sm text-muted-foreground">
          Manage structured data shared by people and workflows in this tenant.
        </p>
      </div>
      <Button
        v-if="auth.administrator"
        @click="openCreate"
      >
        <Plus /> New table
      </Button>
    </header>
    <Input
      v-model="search"
      class="max-w-sm"
      type="search"
      maxlength="100"
      aria-label="Search tables"
      placeholder="Search tables"
    />
    <p
      v-if="error"
      role="alert"
      class="text-sm text-destructive"
    >
      {{ error }}
    </p>
    <p
      v-else-if="loading"
      class="text-sm text-muted-foreground"
    >
      Loading tables…
    </p>
    <p
      v-else-if="!tables.length"
      class="text-sm text-muted-foreground"
    >
      {{ search.trim() ? 'No matching tables.' : 'No internal tables yet.' }}
    </p>
    <ul
      v-else
      class="divide-y rounded-md border"
    >
      <li
        v-for="table in tables"
        :key="table.id"
      >
        <RouterLink
          class="flex items-center gap-2 px-4 py-3 font-medium hover:bg-muted"
          :to="{ name: 'internal-table', params: { id: table.id } }"
        >
          <TableIcon
            :icon="table.icon"
            class="size-4 text-muted-foreground"
          />
          {{ table.name }}
        </RouterLink>
      </li>
    </ul>
    <Dialog v-model:open="creating">
      <DialogContent>
        <DialogHeader>
          <DialogTitle>New table</DialogTitle>
          <DialogDescription>Start with an empty table and add columns when you need them.</DialogDescription>
        </DialogHeader>
        <form
          class="space-y-4"
          @submit.prevent="createTable"
        >
          <Input
            v-model="name"
            aria-label="Table name"
            placeholder="Table name"
            maxlength="100"
            required
          />
          <TableIconPicker
            v-model="icon"
            :choices="iconChoices"
            :disabled="saving"
          />
          <p
            v-if="createError"
            role="alert"
            class="text-sm text-destructive"
          >
            {{ createError }}
          </p>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              :disabled="saving"
              @click="creating = false"
            >
              Cancel
            </Button>
            <Button
              type="submit"
              :disabled="saving || !name.trim()"
            >
              Save
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </section>
</template>
