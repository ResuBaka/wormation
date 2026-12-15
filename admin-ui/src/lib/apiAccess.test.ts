import { describe, expect, it } from 'vitest'

import { apiSurfaces, highlight, scopeDescriptions } from './apiAccess'

describe('apiSurfaces', () => {
  const apis = apiSurfaces('https://wormation.example')

  it('points every snippet at the given origin', () => {
    for (const api of apis) {
      expect(api.snippets.length).toBeGreaterThan(0)
      for (const snippet of api.snippets) expect(snippet.code).toContain('https://wormation.example')
    }
  })

  it('describes every suggested scope', () => {
    for (const api of apis) for (const scope of api.scopes) expect(scopeDescriptions[scope]).toBeTruthy()
  })

  it('keeps JSON snippets valid', () => {
    for (const api of apis) {
      for (const snippet of api.snippets.filter((entry) => entry.language === 'json')) {
        expect(() => JSON.parse(snippet.code)).not.toThrow()
      }
    }
  })
})

describe('highlight', () => {
  it('escapes HTML in every language', () => {
    for (const language of ['shell', 'json', 'toml', 'ts'] as const) {
      expect(highlight('<script>"<b>"</script>', language)).not.toMatch(/<script>|<b>/)
    }
  })

  it('round-trips the text content', () => {
    const code = 'curl -s "$URL" \\\n  -H "Authorization: Bearer ${WORMATION_API_TOKEN}" # note'
    const text = highlight(code, 'shell').replace(/<[^>]+>/g, '').replace(/&quot;/g, '"').replace(/&amp;/g, '&')
    expect(text).toBe(code)
  })

  it('marks JSON keys and strings', () => {
    expect(highlight('{"url": "x"}', 'json')).toBe('{<span class="tok-key">&quot;url&quot;</span>: <span class="tok-string">&quot;x&quot;</span>}')
  })
})

describe('docs links', () => {
  it('point at the public documentation site', () => {
    for (const api of apiSurfaces('https://wormation.example')) {
      expect(api.docs).toMatch(/^https:\/\/docs\.wormation\.com\/wormation\/latest\/[a-z-]+\.html$/)
    }
  })
})
