import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'
import ConditionsField from './ConditionsField.vue'
import TypedOperand from './TypedOperand.vue'
import { type WorkflowOperator } from './operators'

const operators: WorkflowOperator[] = [
  { type: 'String', label: 'is equal to', value: 'stringEquals', arity: 2, operand: 'text' },
  { type: 'Object', label: 'is empty', value: 'objectIsEmpty', arity: 1, operand: 'none' },
]
const base = { nodeId: 'filter', inputId: 'conditions' }
const global = { stubs: { ExpressionModeField: true } }

it('preserves automatic and unknown rows, and uses descriptor defaults only when supported', async () => {
  const rows = [{ left: 'a', operator: 'equals', right: 'b' }, { left: '5', operator: 'future', right: '6' }]
  for (const available of [undefined, operators]) {
    const wrapper = mount(ConditionsField, { props: { ...base, operators: available, modelValue: { convertTypes: true, conditions: rows } }, global })
    expect(wrapper.get('[role=alert]').text()).toContain('future')
    await wrapper.findAll('button').find(b => b.text().includes('Add condition'))?.trigger('click')
    expect(wrapper.emitted('update:modelValue')?.[0]).toEqual([{
      combinator: 'and', convertTypes: true,
      conditions: [...rows, { left: '{{ $json. }}', operator: available ? 'stringEquals' : 'equals', right: '' }],
    }])
    wrapper.unmount()
  }
})

it('shows read-only conversion and ignores stale right operands on unary rows', () => {
  const wrapper = mount(ConditionsField, { props: { ...base, operators, readonly: true,
    modelValue: { convertTypes: true, conditions: [{ operator: 'objectIsEmpty', left: 'a', right: 'unused' }] } }, global })
  expect(wrapper.get('[role=switch]').attributes('aria-checked')).toBe('true')
  expect(wrapper.get('[role=switch]').attributes('disabled')).toBeDefined()
  expect(wrapper.findAll('expression-mode-field-stub')).toHaveLength(1)
  expect(wrapper.text()).not.toContain('Add condition')
  wrapper.unmount()
})

it('quotes string membership, retains JSON and flags incompatible operands', async () => {
  const wrapper = mount(TypedOperand, { props: { id: 'value', label: 'Value', kind: 'json', value: '' } })
  await wrapper.get('input').setValue('priority')
  expect(wrapper.emitted('change')?.at(-1)).toEqual(['"priority"'])
  await wrapper.setProps({ value: '"priority"' })
  await wrapper.get('select').setValue('JSON')
  expect(wrapper.get('input').element.value).toBe('"priority"')
  await wrapper.setProps({ kind: 'length' })
  expect(wrapper.get('[role=alert]').text()).toContain('nonnegative')
  expect(wrapper.get('input').element.value).toBe('"priority"')
  wrapper.unmount()
})
