export const intervals = [1, 2, 3, 4, 5, 6, 10, 12, 15, 20, 30]
export const days = ['MON', 'TUE', 'WED', 'THU', 'FRI', 'SAT', 'SUN']
export const repeats = ['Every N minutes', 'Hourly', 'Daily', 'Weekly', 'Monthly'] as const
export type Schedule = {
  repeat: typeof repeats[number]
  interval: number
  minute: string
  time: string
  days: string[]
  day: string
}
export function preset(): Schedule {
  return { repeat: 'Every N minutes', interval: 15, minute: '00', time: '09:00', days: days.slice(0, 5), day: '1' }
}
const pad = (s: string) => s.padStart(2, '0')
export function scheduleError(s: Schedule) {
  if (s.repeat === 'Every N minutes') return intervals.includes(s.interval) ? '' : 'Select a minute interval.'
  if (s.repeat === 'Hourly') return /^[0-5]?\d$/.test(s.minute) ? '' : 'Enter a minute from 00 to 59.'
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(s.time)) return 'Enter a complete time from 00:00 to 23:59.'
  if (s.repeat === 'Monthly' && !/^([1-9]|[12]\d|3[01])$/.test(s.day)) return 'Enter a day from 1 to 31.'
  if (s.repeat === 'Weekly' && !s.days.length) return 'Select at least one day.'
  return ''
}
export function cron(s: Schedule) {
  if (scheduleError(s)) return undefined
  if (s.repeat === 'Every N minutes') return `*/${s.interval} * * * *`
  if (s.repeat === 'Hourly') return `${Number(s.minute)} * * * *`
  const [h, m] = s.time.split(':')
  return `${Number(m)} ${Number(h)} ${s.repeat === 'Monthly' ? s.day : '*'} * ${s.repeat === 'Weekly' ? s.days.join(',') : '*'}`
}
export function guided(raw: string): Schedule | undefined {
  const [minute, hour, date, , week] = raw.split(' ')
  if (!minute || !hour || !date || !week) return
  const s = preset()
  if (minute.startsWith('*/')) s.interval = Number(minute.slice(2))
  else if (hour === '*') {
    s.repeat = 'Hourly'
    s.minute = pad(minute)
  } else {
    s.time = `${pad(hour)}:${pad(minute)}`
    if (date !== '*') {
      s.repeat = 'Monthly'
      s.day = date
    } else if (week !== '*') {
      s.repeat = 'Weekly'
      s.days = days.filter(d => week.split(',').includes(d))
    } else s.repeat = 'Daily'
  }
  return cron(s) === raw ? s : undefined
}
export function summary(s: Schedule, zone: string) {
  const where = `in ${zone}.`
  switch (s.repeat) {
    case 'Every N minutes': return `Every ${s.interval === 1 ? 'minute' : `${s.interval} minutes`} ${where}`
    case 'Hourly': return `Every hour at :${pad(s.minute)} ${where}`
    case 'Daily': return `Every day at ${s.time} ${where}`
    case 'Monthly': return `Day ${s.day} of each month at ${s.time} ${where}`
    case 'Weekly': {
      const when = s.days.length === 7 ? 'Every day' : s.days.join() === days.slice(0, 5).join()
        ? 'Every weekday' : s.days.map(d => d.slice(0, 1) + d.slice(1).toLowerCase()).join(', ')
      return `${when} at ${s.time} ${where}`
    }
  }
}
