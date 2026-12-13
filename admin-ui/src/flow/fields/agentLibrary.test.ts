import { describe, expect, it } from 'vitest'
import { entries, parseSkill, skillFile } from './agentLibrary'

describe('agent library', () => {
  it('round-trips multiline descriptions and literal instructions without evaluating them', () => {
    const instructions = 'Use {{ $json }} literally.\n---\nAsk for a reference.'
    const description = 'Orders: "pending"\nor delayed'
    expect(parseSkill(skillFile('investigate', description, instructions))).toEqual({ name: 'investigate', description, instructions })
  })

  it('rejects unsupported metadata and malformed bindings instead of overwriting them', () => {
    expect(() => parseSkill('---\nname: test\ndescription: test\nscripts: [run.sh]\n---\nBody')).toThrow()
    expect(() => entries('[null]')).toThrow()
    const existing = [{ kind: 'flow', name: 'customer', flowId: 'original' }]
    expect(entries(JSON.stringify(existing))).toEqual(existing)
    expect(entries(existing)).toEqual(existing)
  })
})
