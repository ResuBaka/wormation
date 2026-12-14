import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import test from 'node:test'
import { directory, sha, verify } from './model.mjs'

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
test('reject missing texts, lost NOTICE, missing MPL sources and container drift', () => {
  for (const change of [
    m => { m.license_texts = {} },
    m => { delete m.components.find(c => c.notice_text).notice_text },
    m => { delete m.components.find(c => c.license === 'MPL-2.0').obligation_notes },
  ]) {
    const copy = structuredClone(model)
    change(copy)
    assert.throws(() => verify(copy, text, license))
  }
  assert.throws(() => verify(model, text.slice(1), license))
})
