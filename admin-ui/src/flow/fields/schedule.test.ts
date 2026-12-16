import { mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import { cron, guided, intervals, preset, summary } from './schedule'
import fixtures from './schedule.fixtures.json'
import ScheduleField from './ScheduleField.vue'
import TimezoneSelect from '@/components/TimezoneSelect.vue'

vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => async () => false }))
function view(expression?: string) {
  return mount(ScheduleField, {
    props: { nodeId: 'clock', config: expression ? { expression } : {}, zoneField: { name: 'timezone', type: 'string', widget: 'timezone', label: 'Time zone' } },
    global: { stubs: { FieldInput: true } },
  })
}
describe('schedule editor', () => {
  it('displays a legacy zone without normalizing it or emitting changes', () => {
    const wrapper = mount(TimezoneSelect, { props: {
      id: 'legacy', label: 'Time zone', modelValue: 'Legacy/Custom', disabled: true,
    } })
    expect(wrapper.get('button').text()).toContain('Legacy/Custom')
    expect(wrapper.get('button').attributes('disabled')).toBeDefined()
    expect(wrapper.emitted('update:modelValue')).toBeUndefined()
    wrapper.unmount()
  })
  it('only recognizes exactly reproducible expressions', () => {
    for (const [raw] of fixtures) {
      const s = guided(String(raw))
      expect(s && cron(s)).toBe(raw)
    }
    for (const interval of intervals) expect(guided(`*/${interval} * * * *`)?.interval).toBe(interval)
    for (const raw of ['*/7 * * * *', '0 9 * * FRI,MON', '0 9 * * * ', '0 24 * * *', '0 9 32 * *']) expect(guided(raw)).toBeUndefined()
    expect(summary({ ...preset(), repeat: 'Weekly' }, 'Europe/Berlin')).toBe('Every weekday at 09:00 in Europe/Berlin.')
  })
  it.each(['30 0 9 * * *', '0 8,17 * * *'])('preserves %s on open and cancellation', async raw => {
    const wrapper = view(raw)
    expect(wrapper.get('input').element.value).toBe(raw)
    await wrapper.findAll('button').find(b => b.text() === 'Replace with preset')?.trigger('click')
    expect(wrapper.emitted('change')).toBeUndefined()
    wrapper.unmount()
  })
  it('does not apply incomplete edits or write implicit defaults, and follows undo', async () => {
    const wrapper = view()
    expect(wrapper.emitted('change')).toBeUndefined()
    await wrapper.get('select').setValue('Weekly')
    const last = () => wrapper.emitted('change')?.at(-1)
    expect(last()).toEqual([{ expression: '0 9 * * MON,TUE,WED,THU,FRI' }])
    await wrapper.get('input[type=time]').setValue('')
    expect(wrapper.get('[role=alert]').text()).toContain('complete time')
    expect(wrapper.emitted('change')).toHaveLength(1)
    await wrapper.setProps({ config: { expression: '0 9 * * SUN' } })
    await wrapper.findAll('button').find(b => b.text() === 'sun')?.trigger('click')
    expect(wrapper.get('[role=alert]').text()).toContain('at least one day')
    expect(wrapper.emitted('change')).toHaveLength(1)
    wrapper.unmount()
  })
})
