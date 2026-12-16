import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'

export const sha = data => createHash('sha256').update(data).digest('hex')
export const directory = 'admin-ui/public/licenses'
export const trademarks = 'Third-party product names and marks belong to their respective owners. Use does not imply endorsement.'

export function render(model) {
  const { components, license_texts } = model
  const summary = components.map(c => `${c.name} ${c.version} | ${c.license} | ${c.shipped_in.join(', ')} | ${c.license_text_id}`)
  const entries = components.map(c => {
    assert(c.license && c.authors && license_texts[c.license_text_id]?.trim().length > 200, `Missing attribution or text: ${c.id}`)
    if (c.notice_text !== undefined) assert(c.notice_text.trim(), `Empty NOTICE: ${c.id}`)
    if (c.license === 'MPL-2.0') assert(c.obligation_notes?.includes('https://'), `Missing source: ${c.id}`)
    return [c.id, c.authors, c.repository, c.obligation_notes, c.notice_text].filter(Boolean).join('\n')
  })
  return [
    model.wormation_license_text,
    `Wormation ${model.wormation_version} — third-party notices\nRetain notices and license terms when redistributing. See component source links for MPL-2.0 files.\n${trademarks}`,
    'Component | License | Shipped in | Text ID\n' + summary.join('\n'),
    ...entries,
    ...Object.entries(license_texts).map(([id, text]) => `${id}\n${text}`),
  ].join('\n\n') + '\n'
}

export function verify(model, text, license) {
  assert(model.components.length > 0)
  assert.equal(model.wormation_license_text, license)
  assert(sha(text) === model.notice_sha256 && render(model) === text, 'Notice / manifest mismatch')
}

export function audit(model, text, license, lucide, reference) {
  for (const component of model.components) {
    const terms = model.license_texts[component.license_text_id]
    if (component.name === '@lucide/vue' || component.name === 'Lucide Icons & Feather Icons') {
      assert(terms === lucide, `${component.id}: restore full Lucide/Feather attribution from @lucide/vue/LICENSE`)
    }
    if (component.license === 'MPL-2.0') {
      assert(component.obligation_notes?.includes(`/${component.name}/${component.version}/download`),
        `${component.id}: restore matching MPL source URL`)
    }
  }
  const entries = new Map(model.components.map(c => [c.id, c]))
  for (const c of reference.components) {
    assert(entries.has(c.id), `${c.id}: restore missing component from fresh build`)
    if (c.notice_text) assert(entries.get(c.id).notice_text === c.notice_text, `${c.id}: restore upstream NOTICE verbatim`)
  }
  assert(sha(text) === reference.notice_sha256, 'Image /licenses/THIRD_PARTY_LICENSES.txt differs; rebuild from fresh notices')
  verify(model, text, license)
}
