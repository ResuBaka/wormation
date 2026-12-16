<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Kind, parse, print, type GraphQLField, type GraphQLSchema } from 'graphql'
import { Button } from '@/components/ui/button'
import { insertField, objectJson, pack, unpack } from './request'
import CodePane from './CodePane.vue'

const props = defineProps<{ schema?: GraphQLSchema; expanded?: boolean }>()
const body = defineModel<string>({ required: true })
const form = ref(unpack(body.value))
const raw = ref(!form.value)
const editor = ref<InstanceType<typeof CodePane>>()
const error = ref('')
watch(body, value => {
  if (!raw.value && (!form.value || pack(form.value) !== value)) {
    form.value = unpack(value)
    raw.value = !form.value
  }
})
const parsed = computed(() => {
  try {
    const doc = parse(form.value?.query ?? '')
    return { doc, operations: doc.definitions.filter(d => d.kind === Kind.OPERATION_DEFINITION) }
  } catch (e) {
    return { error: e instanceof Error ? e.message : 'Invalid document', operations: [] }
  }
})
const variableError = computed(() => {
  const text = form.value?.variables
  if (!text || text.includes('{{')) return ''
  try { objectJson(text) } catch { return 'Variables must be a JSON object.' }
  return ''
})
function choose(event: Event) {
  if (event.target instanceof HTMLSelectElement) change({ operationName: event.target.value })
}
function change(patch: { query?: string; variables?: string; operationName?: string }) {
  const current = form.value
  if (!current) return
  error.value = ''
  Object.assign(current, patch)
  const ops = parsed.value.operations
  if (ops.length && !ops.some(op => op.name?.value === current.operationName)) current.operationName = ''
  body.value = pack(current)
}
function insert(parent: string, field: GraphQLField<unknown, unknown>) {
  const current = form.value
  if (!current || !props.schema || raw.value) {
    error.value = 'Switch to the document editor to insert fields.'
    return
  }
  try {
    change({ query: insertField(props.schema, parent, field, current.query, editor.value?.cursor() ?? 0, current.operationName) })
  } catch (e) { error.value = e instanceof Error ? e.message : 'Cannot insert field' }
}
function toggle() {
  error.value = ''
  if (raw.value) {
    form.value = unpack(body.value)
    if (!form.value) {
      error.value = 'This payload needs raw mode. Check the JSON, query string and variables object.'
      return
    }
  }
  raw.value = !raw.value
}
defineExpose({ insert })
</script>

<template>
  <section
    class="flex min-w-0 flex-col gap-2 text-sm"
    :class="{ 'h-full': expanded }"
  >
    <div class="flex flex-wrap items-center justify-between gap-1">
      <strong>{{ raw ? 'Raw JSON payload' : 'GraphQL document' }}</strong>
      <Button
        size="sm"
        variant="ghost"
        @click="toggle"
      >
        {{ raw ? 'Document editor' : 'Raw JSON payload' }}
      </Button>
    </div>
    <p
      v-if="error"
      class="text-destructive"
      role="alert"
    >
      {{ error }}
    </p>
    <template v-if="raw || !form">
      <p class="text-muted-foreground">
        The entire POST body, including query, variables and operationName. Workflow expressions are supported.
      </p>
      <CodePane
        v-model="body"
        label="Raw JSON payload"
        class="h-52 flex-auto"
      />
    </template>
    <template v-else>
      <CodePane
        ref="editor"
        :model-value="form.query"
        document
        :schema="schema"
        label="GraphQL document"
        class="h-44 min-h-36 flex-auto"
        @update:model-value="change({ query: $event })"
      />
      <div class="flex flex-wrap items-center justify-between text-xs text-muted-foreground">
        <span>{{ schema ? 'Ctrl+Space for suggestions' : 'Load a schema for suggestions' }}</span>
        <Button
          size="sm"
          variant="ghost"
          :disabled="!parsed.doc"
          @click="parsed.doc && change({ query: print(parsed.doc) })"
        >
          Format
        </Button>
      </div>
      <p
        v-if="form.query && parsed.error"
        class="text-xs text-destructive"
      >
        {{ parsed.error }}
      </p>
      <label v-if="parsed.operations.length > 1">
        Operation
        <select
          class="w-full rounded border bg-background p-1"
          :value="form.operationName"
          @change="choose"
        >
          <option value="">Select an operation</option>
          <option
            v-for="op in parsed.operations"
            :key="op.loc?.start"
            :disabled="!op.name"
            :value="op.name?.value"
          >{{ op.name?.value || 'Name this operation first' }}</option>
        </select>
      </label>
      <strong>Variables</strong>
      <CodePane
        :model-value="form.variables"
        label="Variables"
        class="h-24 min-h-20 resize-y"
        @update:model-value="change({ variables: $event })"
      />
      <p
        v-if="variableError"
        class="text-xs text-destructive"
      >
        {{ variableError }}
      </p>
      <details>
        <summary class="cursor-pointer">
          Request preview
        </summary>
        <pre class="whitespace-pre-wrap break-all text-xs">{{ body }}</pre>
      </details>
    </template>
  </section>
</template>
