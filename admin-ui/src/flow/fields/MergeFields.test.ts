import { mount } from '@vue/test-utils'
import { expect, test } from 'vitest'
import MergeFields from './MergeFields.vue'

test('adds multiple match rows and preserves paths when changing input count', async () => {
  const wrapper = mount(MergeFields, {
    props: { count: 2, 'onUpdate:modelValue': (modelValue: string[][]): void => { void wrapper.setProps({ modelValue }) } },
  })
  await wrapper.get('button').trigger('click')
  await wrapper.get('input').setValue('customer.id')
  await wrapper.get('label:nth-of-type(2) input').setValue('buyer')
  await wrapper.setProps({ count: 4 })
  await wrapper.get('label:nth-of-type(4) input').setValue('owner')
  await wrapper.setProps({ count: 2 })
  await wrapper.get('button:not([aria-label])').trigger('click')
  await wrapper.get('[aria-label="Remove matching field 3"]').trigger('click')
  expect(wrapper.props('modelValue')).toEqual([['customer.id', 'buyer', '', 'owner']])
})
