import { enableAutoUnmount, shallowMount } from '@vue/test-utils'
import { afterEach, expect, test } from 'vitest'
import { DATA_FIELD, DATA_FIELD_LABEL, dataFields, dragDataField } from '../dataMapping'
import AssignmentsField from './AssignmentsField.vue'

enableAutoUnmount(afterEach)

// jsdom has no DataTransfer. Exercise the same producer as the Input pane.
function transfer(item: object, path: string) {
  const field = dataFields([item]).find(f => f.path === path)
  if (!field) throw new Error(`Missing input ${path}`)
  const data = new Map<string, string>()
  const dataTransfer = {
    effectAllowed: 'uninitialized',
    get types() { return [...data.keys()] },
    getData: (key: string) => data.get(key) ?? '',
    setData: (key: string, value: string) => data.set(key, value),
  } satisfies Pick<DataTransfer, 'effectAllowed' | 'getData' | 'setData' | 'types'>
  dragDataField({ dataTransfer }, field)
  return { data, dataTransfer }
}

test('successive drops preserve the source path and avoid assigned roots', async () => {
  const wrapper = shallowMount(AssignmentsField, { props: { nodeId: 'set' } })
  const target = wrapper.get('.assignments > div:last-child')
  const item = { customer: { email: 'one' }, billing: { email: 'two' } }
  const first = { name: 'email', value: '{{ $json.customer.email }}', type: 'auto' }
  const second = { name: 'email_2', value: '{{ $json.billing.email }}', type: 'auto' }
  await target.trigger('drop', transfer(item, '$json.customer.email'))
  expect(wrapper.emitted('update:modelValue')?.[0]).toEqual([[first]])
  await wrapper.setProps({ modelValue: [first] })
  await target.trigger('drop', transfer(item, '$json.billing.email'))
  expect(wrapper.emitted('update:modelValue')?.[1]).toEqual([[first, second]])
  const nested = { name: 'email.domain', value: 'draft' }
  await wrapper.setProps({ modelValue: [nested, second] })
  await target.trigger('drop', transfer(item, '$json.customer.email'))
  expect(wrapper.emitted('update:modelValue')?.[2]).toEqual([[nested, second, { ...first, name: 'email_3' }]])
})

test('cancellation and incomplete drags do not add fields; read-only hides the target', async () => {
  const wrapper = shallowMount(AssignmentsField, { props: { nodeId: 'set' } })
  const target = wrapper.get('.assignments > div:last-child')
  const payload = transfer({ age: 23 }, '$json.age')
  const idle = target.classes()
  await target.trigger('dragover', payload)
  expect(target.classes()).not.toEqual(idle)
  window.dispatchEvent(new Event('dragend'))
  await wrapper.vm.$nextTick()
  expect(target.classes()).toEqual(idle)
  payload.data.set(DATA_FIELD, '{{  }}')
  await target.trigger('drop', payload)
  payload.data.delete(DATA_FIELD_LABEL)
  payload.data.set(DATA_FIELD, '{{ $json.age }}')
  await target.trigger('drop', payload)
  payload.data.delete(DATA_FIELD)
  await target.trigger('drop', payload)
  expect(wrapper.emitted('update:modelValue')).toBeUndefined()
  await wrapper.setProps({ readonly: true })
  expect(wrapper.text()).not.toContain('Drop an input field here')
})
