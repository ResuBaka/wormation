import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import test from 'node:test'
import { audit, directory, sha, verify } from './model.mjs'

const read = path => readFileSync(path, 'utf8')
const model = JSON.parse(read(`${directory}/third-party-licenses.json`))
const text = read(`${directory}/THIRD_PARTY_LICENSES.txt`)
const license = read('LICENSE')
test('locked inputs, full Lucide attribution and canonical notices agree', () => {
  verify(model, text, license)
  for (const path of ['Cargo.lock', 'pnpm-lock.yaml']) assert.equal(sha(read(path)), model.generated_from[path])
  assert(text.includes(read(`${directory}/lucide.txt`)))
  assert(text.includes('2013-present Cole Bemis'))
  assert(text.includes('2026 Lucide Icons and Contributors'))
  assert(model.components.some(c => c.name === 'object_store' && c.notice_text?.includes('Apache')))
})
test('reject an incompatible package even when the workspace has tooling exceptions', () => {
  const result = spawnSync(process.execPath, ['admin-ui/scripts/check-licenses.mjs', '--workspace'],
    { input: JSON.stringify({ Proprietary: [{ name: 'fixture' }] }), encoding: 'utf8' })
  assert.equal(result.status, 1)
  assert.match(result.stderr, /not allowed: Proprietary: fixture/)
})
const lucide = read('admin-ui/node_modules/@lucide/vue/LICENSE')
test('audit clean distribution and exclude build-only dependencies', () => {
  assert.equal(lucide, read(`${directory}/lucide.txt`))
  audit(model, text, license, lucide, model)
  for (const name of ['vite', 'vitest', 'tonic-prost-build', 'cssparser-macros']) {
    assert(!model.components.some(c => c.name === name), `unexpected ${name}`)
  }
})
for (const [failure, mutate] of [
  [/restore full Lucide\/Feather/, m => {
    const icons = m.components.find(c => c.name === '@lucide/vue')
    m.license_texts[icons.license_text_id] = lucide.replace('Cole Bemis', '')
  }],
  [/object_store.*restore upstream NOTICE/, m => { delete m.components.find(c => c.name === 'object_store').notice_text }],
  [/restore matching MPL source/, m => { delete m.components.find(c => c.license === 'MPL-2.0').obligation_notes }],
]) {
  test(`audit reports ${failure}`, () => {
    const copy = structuredClone(model)
    mutate(copy)
    assert.throws(() => audit(copy, text, license, lucide, model), failure)
  })
}
test('audit rejects truncated and substituted image notices', () => {
  for (const content of ['', text.slice(1), text + 'changed']) {
    assert.throws(() => audit(model, content, license, lucide, model), /rebuild from fresh notices/)
  }
})
