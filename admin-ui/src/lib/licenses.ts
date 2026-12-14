function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function string(value: unknown): string {
  if (typeof value !== 'string') throw Error('Expected license field')
  return value
}

export function parseNotices(data: unknown) {
  if (!record(data) || data.schema_version !== 1 || !Array.isArray(data.components) || !data.components.length) throw Error('Missing components')
  const texts = data.license_texts
  if (!record(texts)) throw Error('Missing license texts')
  const components = data.components.map((entry: unknown) => {
    if (!record(entry) || !Array.isArray(entry.shipped_in)) throw Error('Invalid component')
    const repository = string(entry.repository)
    const text = string(texts[string(entry.license_text_id)])
    const name = string(entry.name)
    const license = string(entry.license)
    const authors = string(entry.authors)
    return {
      id: string(entry.id), name, license, authors, version: string(entry.version),
      scopes: entry.shipped_in.map(string), asset: entry.ecosystem === 'asset',
      repository: /^https?:\/\//.test(repository) ? repository : '',
      text, notice: string(entry.notice_text ?? ''), notes: string(entry.obligation_notes ?? ''),
      search: [name, license, authors, ...text.match(/^.*(?:copyright|©).*$/gim) ?? []].join(' ').toLowerCase(),
    }
  })
  return { version: string(data.wormation_version), components }
}
