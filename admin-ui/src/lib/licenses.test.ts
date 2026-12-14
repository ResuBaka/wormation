import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'

import { parseNotices } from './licenses'

it('indexes secondary copyright holders and retains full notices', () => {
  const data = JSON.parse(readFileSync('public/licenses/third-party-licenses.json', 'utf8'))
  const { components } = parseNotices(data)
  const icons = components.find(c => c.asset && c.search.includes('cole bemis'))
  expect(icons?.text).toEqual(readFileSync('public/licenses/lucide.txt', 'utf8'))
  expect(components.find(c => c.name === 'object_store')?.notice).toContain('Apache')
  expect(() => parseNotices({ ...data, license_texts: {} })).toThrow()
})
