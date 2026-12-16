<script setup lang="ts">
import { Maximize2 } from '@lucide/vue'
import { computed, ref, watch } from 'vue'
import { Button } from '@/components/ui/button'
import { useAuthStore } from '@/stores/auth'
import NodeEditorDialog from '../NodeEditorDialog.vue'
import DatabaseCatalogPicker from './DatabaseCatalogPicker.vue'
import SqlCode from './SqlCode.vue'
import SqlExecution from './SqlExecution.vue'
import { identifier, type Dialect } from './sql'

const props = defineProps<{
  inputId: string; nodeId?: string; label: string; example?: string; required?: boolean
  dialect: Dialect; credential?: string; readonly?: boolean
}>()
const model = defineModel<string>({ required: true })
const auth = useAuthStore()
const open = ref(false)
const browse = ref(false)
const draft = ref('')
const editor = ref<InstanceType<typeof SqlCode>>()
const namespace = ref('')
const relation = ref('')
const column = ref('')
const schemas = ref<string[]>([])
const relations = ref<string[]>([])
const columns = ref<string[]>([])
const scope = computed(() => props.dialect === 'PostgreSQL' ? 'Schema' : 'Database')
const hint = computed(() => `SQL is literal. ${props.example} · Bound parameters: ["{{ $json.value }}"]. ${
  props.dialect === 'PostgreSQL' ? 'Positions start at $1.' : 'Each ? consumes the next value in order.'
}`)
const names = computed(() => [
  ...schemas.value.map(label => ({ label, type: 'namespace', apply: identifier(props.dialect, label) })),
  ...relations.value.map(label => ({ label, type: 'class', apply: identifier(props.dialect, namespace.value, label) })),
  ...columns.value.map(label => ({ label, type: 'property', apply: identifier(props.dialect, label) })),
])
watch(namespace, () => { relation.value = ''; relations.value = [] }, { flush: 'sync' })
watch(relation, () => { column.value = ''; columns.value = [] }, { flush: 'sync' })
watch([browse, () => props.credential], () => { namespace.value = ''; schemas.value = [] }, { flush: 'sync' })
watch([() => auth.user?.tenantId, () => auth.tenantContextStale, () => props.readonly], () => { open.value = false }, { flush: 'sync' })
let initial = ''
watch(open, visible => {
  browse.value = false
  draft.value = initial = visible ? model.value : ''
}, { flush: 'sync' })
function apply() {
  if (!open.value || props.readonly || auth.tenantContextStale) return
  if (draft.value !== initial) model.value = draft.value
  open.value = false
}
</script>

<template>
  <SqlCode
    v-model="model"
    :input-id="inputId"
    :label="label"
    :dialect="dialect"
    :required="required"
    :example="example"
    :readonly="readonly"
  />
  <p class="text-xs text-muted-foreground">
    {{ dialect }} · {{ hint }}
  </p>
  <Button
    v-if="!readonly"
    size="sm"
    variant="outline"
    :disabled="auth.tenantContextStale"
    @click="open = true"
  >
    <Maximize2 /> Expand editor
  </Button>
  <NodeEditorDialog
    v-if="!readonly"
    v-model:open="open"
    :title="`${dialect} SQL`"
    :description="hint"
  >
    <template #toolbar>
      <Button
        variant="outline"
        :aria-expanded="browse"
        @click="browse = !browse"
      >
        Browse schema
      </Button>
    </template>
    <div class="flex min-h-0 flex-1 flex-col md:flex-row">
      <aside
        v-if="browse && open"
        class="max-h-[34dvh] shrink-0 space-y-3 overflow-auto border-r p-3 text-sm md:max-h-none md:w-80"
      >
        <p v-if="!credential">
          Select a database credential in the inspector to browse names.
        </p>
        <template v-else>
          <label :for="`${inputId}-scope`">{{ scope }}</label>
          <DatabaseCatalogPicker
            v-model="namespace"
            :input-id="`${inputId}-scope`"
            :credential="credential"
            :label="scope"
            @page="schemas = $event"
          />
          <template v-if="namespace">
            <label :for="`${inputId}-relation`">Table or view</label>
            <DatabaseCatalogPicker
              v-model="relation"
              :input-id="`${inputId}-relation`"
              :credential="credential"
              :namespace="namespace"
              label="Table or view"
              @page="relations = $event"
            />
          </template>
          <template v-if="relation">
            <Button
              size="sm"
              variant="outline"
              @click="editor?.insert(identifier(dialect, namespace, relation))"
            >
              Insert relation
            </Button>
            <DatabaseCatalogPicker
              v-model="column"
              :credential="credential"
              :namespace="namespace"
              :relation="relation"
              label="Column"
              @page="columns = $event"
            />
            <Button
              size="sm"
              variant="outline"
              :disabled="!column"
              @click="editor?.insert(identifier(dialect, column))"
            >
              Insert column
            </Button>
          </template>
        </template>
      </aside>
      <SqlExecution
        v-if="open"
        :node-id="nodeId"
        :sql="draft"
      >
        <SqlCode
          ref="editor"
          v-model="draft"
          expanded
          :input-id="`${inputId}-expanded`"
          :label="label"
          :dialect="dialect"
          :names="names"
          :required="required"
          :example="example"
        />
      </SqlExecution>
    </div>
    <template #actions>
      <Button
        variant="outline"
        @click="open = false"
      >
        Cancel
      </Button>
      <Button @click="apply">
        Apply to node
      </Button>
    </template>
  </NodeEditorDialog>
</template>
