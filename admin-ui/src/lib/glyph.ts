// Plugin package icons (plan 179). The server sends only validated glyph trees
// (crates/plugin-host/src/icon.rs); the client checks tags, attribute names and
// values again before it creates SVG elements, and never renders markup.
import { h, type VNode } from 'vue'

import type { IconElement, IconGlyph } from '@/gen/wormation/v1/flow_pb'

const SVG_NS = 'http://www.w3.org/2000/svg'
const TAGS = new Set(['g', 'path', 'circle', 'ellipse', 'rect', 'line', 'polyline', 'polygon'])
const PRESENTATION = [
  'fill', 'stroke', 'stroke-width', 'stroke-linecap', 'stroke-linejoin', 'stroke-miterlimit',
  'stroke-dasharray', 'stroke-dashoffset', 'fill-rule', 'clip-rule', 'opacity', 'fill-opacity',
  'stroke-opacity', 'transform',
]
const GEOMETRY = ['d', 'cx', 'cy', 'r', 'rx', 'ry', 'x', 'y', 'width', 'height', 'x1', 'y1', 'x2', 'y2', 'points']
const ROOT_ATTRS = new Set(PRESENTATION)
const SHAPE_ATTRS = new Set([...PRESENTATION, ...GEOMETRY])
// Numbers, path commands, hex colours, keywords and transform functions.
const VALUE = /^[#A-Za-z0-9.,+\-\s()%]*$/
const MAX_DEPTH = 8

function safeValue(value: string): boolean {
  return value.length <= 4096 && VALUE.test(value) && !/url\s*\(/i.test(value)
}

function filterAttrs(attrs: Record<string, string>, allowed: Set<string>): Record<string, string> {
  const out: Record<string, string> = {}
  for (const [name, value] of Object.entries(attrs)) {
    if (allowed.has(name) && safeValue(value)) out[name] = value
  }
  return out
}

function element(node: IconElement, depth: number): VNode | null {
  if (!TAGS.has(node.tag) || depth > MAX_DEPTH) return null
  const children = node.tag === 'g'
    ? node.children.map((child) => element(child, depth + 1)).filter((child): child is VNode => child !== null)
    : []
  const allowed = node.tag === 'g' ? ROOT_ATTRS : SHAPE_ATTRS
  return h(node.tag, filterAttrs(node.attrs, allowed), children)
}

/** True when the glyph has a usable viewBox and at least one shape. */
export function validGlyph(glyph: IconGlyph | undefined): glyph is IconGlyph {
  if (!glyph) return false
  const box = glyph.viewBox.trim().split(/[\s,]+/).map(Number)
  return box.length === 4 && box.every(Number.isFinite) && box[2] > 0 && box[3] > 0
    && glyph.children.some((child) => TAGS.has(child.tag))
}

/** The glyph as an `<svg>` VNode sized like Lucide icons (24 × 24 by default). */
export function renderGlyph(glyph: IconGlyph): VNode {
  return h(
    'svg',
    {
      xmlns: SVG_NS,
      width: 24,
      height: 24,
      viewBox: glyph.viewBox,
      ...filterAttrs(glyph.attrs, ROOT_ATTRS),
    },
    glyph.children.map((child) => element(child, 1)).filter((child): child is VNode => child !== null),
  )
}
