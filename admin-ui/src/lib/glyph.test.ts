import { create } from '@bufbuild/protobuf'
import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'

import NodeIcon from '@/components/NodeIcon.vue'
import { type IconElement, IconElementSchema, IconGlyphSchema } from '@/gen/wormation/v1/flow_pb'

import { validGlyph } from './glyph'

const el = (tag: string, attrs: Record<string, string> = {}, children: IconElement[] = []): IconElement =>
  create(IconElementSchema, { tag, attrs, children })

const vash = create(IconGlyphSchema, {
  viewBox: '0 0 64 64',
  children: [
    el('rect', { width: '64', height: '64', rx: '14', fill: '#100C2A' }),
    el('g', { transform: 'translate(1, 2)' }, [
      el('polyline', { points: '16,19 30,45 44,19', fill: 'none', stroke: '#ffffff', 'stroke-width': '7.5' }),
    ]),
    el('circle', { cx: '50', cy: '45', r: '5.5', fill: '#FF4B4B' }),
  ],
})

describe('plugin glyphs', () => {
  it('renders a glyph as SVG elements instead of the built-in icon', () => {
    const wrapper = mount(NodeIcon, { props: { name: 'globe', glyph: vash }, attrs: { class: 'size-4' } })
    const svg = wrapper.get('svg')
    expect(svg.attributes('viewBox')).toBe('0 0 64 64')
    expect(svg.attributes('aria-hidden')).toBe('true')
    expect(svg.classes()).toContain('size-4')
    expect(wrapper.findAll('rect')).toHaveLength(1)
    expect(wrapper.get('g polyline').attributes('stroke-width')).toBe('7.5')
    expect(wrapper.get('circle').attributes('fill')).toBe('#FF4B4B')
  })

  it('drops tags, attributes and values outside the allowlist', () => {
    const hostile = create(IconGlyphSchema, {
      viewBox: '0 0 24 24',
      attrs: { onload: 'alert(1)', fill: 'url(#x)', stroke: 'currentColor' },
      children: [
        el('script', { href: 'x' }),
        el('image', { href: 'https://example.org/x.png' }),
        el('path', { d: 'M0 0L24 24', onclick: 'alert(1)', style: 'fill:red', fill: 'url(https://x)' }),
      ],
    })
    const html = mount(NodeIcon, { props: { glyph: hostile } }).html()
    expect(html).toContain('<path d="M0 0L24 24"')
    expect(html).toContain('stroke="currentColor"')
    for (const bad of ['script', 'image', 'onload', 'onclick', 'style', 'url(']) expect(html).not.toContain(bad)
  })

  it('falls back to the built-in icon for an unusable glyph', () => {
    expect(validGlyph(undefined)).toBe(false)
    expect(validGlyph(create(IconGlyphSchema, { viewBox: '0 0 0 24', children: [el('rect')] }))).toBe(false)
    expect(validGlyph(create(IconGlyphSchema, { viewBox: '0 0 24 24', children: [el('script')] }))).toBe(false)
    const wrapper = mount(NodeIcon, { props: { name: 'globe', glyph: create(IconGlyphSchema, { viewBox: 'x' }) } })
    expect(wrapper.get('svg').classes()).toContain('lucide-globe')
  })
})
