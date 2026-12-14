import { expect, it } from 'vitest'
import { renderMarkdown, safeLink } from '@/lib/markdown'
import { changeKind, contrast, stickyNote, STICKY_NOTE_KINDS } from './stickyNote'

it('resolves kinds and defaults without losing chosen colors', () => {
  expect(new Set(STICKY_NOTE_KINDS.map(k => k.icon)).size).toBe(6)
  expect(STICKY_NOTE_KINDS.map(({ kind }) => stickyNote({ kind }).color)).toEqual(['amber', 'blue', 'green', 'orange', 'rose', 'purple'])
  expect(stickyNote(changeKind({ color: 'amber' }, 'info')).color).toBe('blue')
  expect(stickyNote(changeKind({ color: 'purple' }, 'warning')).color).toBe('purple')
  expect(stickyNote(changeKind({ color: '#bfac00' }, 'danger')).color).toBe('#BFAC00')
  expect(stickyNote({ kind: 'bad', color: 'red;', fontSize: 1, height: NaN, showTitle: 'no' })).toMatchObject({
    type: { kind: 'note', title: 'Sticky Note' }, color: 'amber', fontSize: 'sm', width: 200, height: undefined, showTitle: true,
  })
  expect(stickyNote({ width: 1, height: 9000 })).toMatchObject({ width: 160, height: 1200 })
})

it('keeps foreground readable across custom backgrounds including midtones', () => {
  for (const color of ['#000000', '#FFFFFF', '#FACC15', '#2563EB', '#EF4444', '#7C3AED', '#777777']) {
    const fg = stickyNote({ color }).style['--note-fg']
    expect(contrast(color, fg ?? color)).toBeGreaterThanOrEqual(4.5)
  }
})

it('renders formatted notes with inert tasks and no executable markup or remote images', () => {
  const el = document.createElement('div')
  el.innerHTML = renderMarkdown(`# Title
**bold** *em* ~~strike~~

- [x] Done

> Quote

\`\`\`
code
\`\`\`

[safe](https://example.test) [bad](javascript:alert) [local](/test)
![alt](https://example.test/a)

<script>alert(1)</script><img onerror=alert(1)>`, true) ?? ''
  for (const selector of ['h1', 'strong', 'em', 'del', 'ul li', 'input:checked:disabled', 'blockquote', 'pre code', 'a[target=_blank][rel="noopener noreferrer"]']) {
    expect(el.querySelector(selector), selector).not.toBeNull()
  }
  expect(el.querySelectorAll('a')).toHaveLength(1)
  expect(el.querySelector('img,script')).toBeNull()
  expect(el.textContent).toContain('<script>')
  expect(safeLink('mailto:example@example.test')).toBe(true)
  expect(safeLink('javascript:alert(1)')).toBe(false)
})
