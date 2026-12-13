export function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

export function entries(value: unknown): Record<string, unknown>[] {
  const parsed: unknown = typeof value === 'string' ? JSON.parse(value.trim() || '[]') : value ?? []
  if (!Array.isArray(parsed) || !parsed.every(record)) throw new Error('Expected a JSON array of objects.')
  return parsed
}

export function skillFile(name: string, description: string, instructions: string) {
  return `---\nname: ${JSON.stringify(name)}\ndescription: ${JSON.stringify(description)}\n---\n${instructions}`
}

export function parseSkill(text: string) {
  const match = /^---\nname: ([^\n]+)\ndescription: ([^\n]+)\n---\n([\s\S]+)$/.exec(text.replace(/\r\n/g, '\n'))
  if (!match) throw new Error('Use name and description on separate lines between --- markers, followed by Markdown instructions.')
  function scalar(value: string) {
    if (value.startsWith('"')) {
      const parsed: unknown = JSON.parse(value)
      if (typeof parsed === 'string') return parsed
      throw new Error('Expected a text value.')
    }
    return value.trim()
  }
  return { name: scalar(match[1]), description: scalar(match[2]), instructions: match[3] }
}
