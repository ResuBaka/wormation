<script setup lang="ts">
import { computed, shallowRef, toRaw, watch } from 'vue'

import FilterBuilder from '@/components/FilterBuilder.vue'
import { isFilterRecord, type FilterGroup } from '@/components/filterBuilder'
import ExpressionModeField from './ExpressionModeField.vue'
import { type ConditionGroup, OPERATORS, isUnary, newCondition, type WorkflowOperator } from './operators'
import WorkflowOperatorPicker from './WorkflowOperatorPicker.vue'
import TypedOperand from './TypedOperand.vue'
import { Switch } from '@/components/ui/switch'

const props = defineProps<{ inputId: string; nodeId: string; runId?: string; readonly?: boolean; operators?: WorkflowOperator[]; title?: string }>()
const model = defineModel<ConditionGroup>()
const tree = shallowRef<FilterGroup>()
const defaults = computed(() => {
  const initial = newCondition(props.operators)
  return { field: initial.left, operator: initial.operator, operands: initial.right }
})
const typed = (id?: string) => props.operators?.find(o => o.value === id)
function leftKind(id?: string) {
  const op = typed(id)
  if (!op || (op.arity === 1 && op.type !== 'Boolean') || /(?:Exists|Empty)$/.test(op.value)) return 'text'
  switch (op.type) {
    case 'Number': return 'number'
    case 'Date & Time': return 'timestamp'
    case 'Boolean': return 'boolean'
    case 'Array': return 'array'
    default: return 'text'
  }
}
let lastEmitted: ConditionGroup | undefined
let loaded = 0

function read(value: unknown, id: string, depth = 1): FilterGroup | undefined {
  if (!isFilterRecord(value) || depth > 4) return
  if ('convertTypes' in value && (depth !== 1 || typeof value.convertTypes !== 'boolean')) return
  const { combinator = 'and', conditions = [] } = value
  if ((combinator !== 'and' && combinator !== 'or') || !Array.isArray(conditions)) return
  const children: FilterGroup['children'] = []
  for (const [index, condition] of conditions.entries()) {
    if (!isFilterRecord(condition) || 'convertTypes' in condition) return
    const childId = `${id}-${index}`
    if ('conditions' in condition || 'combinator' in condition) {
      if ('operator' in condition || !('combinator' in condition) || !('conditions' in condition)) return
      const child = read(condition, childId, depth + 1)
      if (!child) return
      children.push(child)
    } else {
      const { left = '', operator, right = '' } = condition
      if (typeof left !== 'string' || typeof operator !== 'string' || typeof right !== 'string') return
      children.push({ id: childId, kind: 'condition', field: left, operator, operands: right })
    }
  }
  return { id, kind: 'group', combinator, children }
}

function write(group: FilterGroup): ConditionGroup {
  return {
    combinator: group.combinator,
    conditions: group.children.map((entry) => entry.kind === 'group' ? write(entry) : {
      left: entry.field ?? '',
      operator: entry.operator ?? '',
      right: typeof entry.operands === 'string' ? entry.operands : '',
    }),
  }
}

watch(model, (value) => {
  if (tree.value && toRaw(value) === lastEmitted) return
  tree.value = read(value === undefined ? {} : value, `loaded-${++loaded}`)
}, { immediate: true })

function set(group: FilterGroup, convert = model.value?.convertTypes) {
  tree.value = group
  lastEmitted = write(group)
  if (convert) lastEmitted.convertTypes = true
  model.value = lastEmitted
}
</script>

<template>
  <FilterBuilder
    v-if="tree"
    :key="tree.id"
    :model-value="tree"
    :title="title ?? 'Conditions'"
    :fields="[]"
    :operators="() => OPERATORS"
    :defaults="defaults"
    :limits="{ conditions: tree.children.some((entry) => entry.kind === 'group') ? 64 : Infinity, groups: 16, depth: 4 }"
    :readonly="readonly"
    keep-operands-on-operator-change
    @update:model-value="set"
  >
    <template #field="{ condition, label, update }">
      <ExpressionModeField
        :model-value="condition.field"
        :node-id="nodeId"
        :run-id="runId"
        :input-id="`${inputId}-${condition.id}-left`"
        :label="`${label} left value`"
        placeholder="Left value"
        :readonly="readonly"
        @update:model-value="update(String($event))"
      >
        <template #default="{ value, update: plain }">
          <TypedOperand
            :id="`${inputId}-${condition.id}-left`"
            :label="`${label} left value`"
            :kind="leftKind(condition.operator)"
            :value="String(value ?? '')"
            :readonly="readonly"
            @change="plain"
          />
        </template>
      </ExpressionModeField>
    </template>
    <template
      v-if="operators?.length"
      #operator="{ condition, update }"
    >
      <WorkflowOperatorPicker
        :operators="operators"
        :value="condition.operator"
        :readonly="readonly"
        @select="update"
      />
    </template>
    <template #operands="{ condition, label, update }">
      <p
        v-if="!typed(condition.operator) && !OPERATORS.some(({ value }) => value === condition.operator)"
        role="alert"
        class="text-xs text-destructive"
      >
        Choose a condition operator. Unknown selection: {{ condition.operator }}
      </p>
      <ExpressionModeField
        v-else-if="condition.operator && !isUnary(condition.operator) && typed(condition.operator)?.arity !== 1"
        :model-value="condition.operands"
        :node-id="nodeId"
        :run-id="runId"
        :input-id="`${inputId}-${condition.id}-right`"
        :label="`${label} right value`"
        placeholder="Right value"
        :readonly="readonly"
        @update:model-value="update(String($event))"
      >
        <template #default="{ value, update: plain }">
          <TypedOperand
            :id="`${inputId}-${condition.id}-right`"
            :label="`${label} right value`"
            :kind="typed(condition.operator)?.operand ?? 'text'"
            :value="String(value ?? '')"
            :readonly="readonly"
            @change="plain"
          />
        </template>
      </ExpressionModeField>
    </template>
  </FilterBuilder>
  <p
    v-else
    role="alert"
    class="text-sm text-destructive"
  >
    These conditions could not be opened. Open the node’s JSON to repair them.
  </p>
  <div
    v-if="tree && operators?.length"
    class="mt-3 space-y-1"
  >
    <label class="flex items-center justify-between gap-2 text-sm">
      Convert types where required
      <Switch
        :aria-label="`${title ?? 'Conditions'}: Convert types where required`"
        :model-value="!!model?.convertTypes"
        :disabled="readonly"
        @update:model-value="set(tree, $event)"
      />
    </label>
    <p class="text-xs text-muted-foreground">
      Convert number, boolean and string values in this group and its subgroups. Legacy comparisons remain automatic.
    </p>
  </div>
</template>
