import { expect, it, vi } from 'vitest'
import fixtures from './pin-fixtures.json'
import { capturePins, parseItems, pinBytes, pinLimit, planPins, readPins, validatePins } from './pins'

it.each(fixtures)('plans $edges from effective sources', ({ edges, pins, disabled, steps, direct }) => {
  const nodes = [...new Set(edges.flatMap(e => e.split(':')))].map(id => ({
    id, position: { x: 0, y: 0 },
    data: { type: 'core.noop', config: {}, disabled: id === disabled, pinData: pins.includes(id) ? '{"main":[{}]}' : '' },
  }))
  const plan = planPins(nodes, edges.map(id => {
    const [source = '', target = ''] = id.split(':')
    return { id, source, target }
  }), 's', 't')
  expect([...(plan?.steps ?? [])].sort()).toEqual(steps)
  expect(plan?.direct ?? false).toBe(direct)
})

it('distinguishes omitted and empty ports and rejects malformed samples', () => {
  const pins = readPins('{"yes":[]}')
  expect(pins.yes).toEqual([])
  expect(pins.no).toBeUndefined()
  expect(() => validatePins(pins, ['no'])).toThrow('ports')
  for (const json of ['{', '{}', '[1]', '[null]', '[[]]']) expect(() => parseItems(json)).toThrow()
})

it('counts UTF-8 bytes at the exact limit including map overhead', () => {
  const pins = { main: [{ title: 'ä' }] }
  pins.main[0].title += 'x'.repeat(pinLimit - pinBytes(pins))
  expect(validatePins(pins, ['main'])).toBe(JSON.stringify(pins))
  pins.main[0].title += 'x'
  expect(() => validatePins(pins, ['main'])).toThrow('1 MiB')
})

it('limits complete-port fetches and applies nothing after a partial failure', async () => {
  const old = { a: [{ keep: true }] }
  const fetch = vi.fn(async (key: string, remaining: number) => {
    if (key === 'b') {
      expect(remaining).toBe(pinLimit - pinBytes({ a: [{ id: 1 }], b: [] }) + 2)
      throw Error('expired')
    }
    return '[{"id":1}]'
  })
  await expect(capturePins(old, ['a', 'b', 'c'], ['a', 'b', 'c'], fetch)).rejects.toThrow('expired')
  expect(fetch).toHaveBeenCalledTimes(2)
  expect(old).toEqual({ a: [{ keep: true }] })
})
