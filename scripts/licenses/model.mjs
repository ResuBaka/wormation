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
