import emoji from './emoji.json'
import lucide from './lucide.json'

export type IconKind = 'lucide' | 'emoji'

export interface IconChoice {
  id: string
  label: string
  kind: IconKind
  topics: string[]
  terms: string[]
}

export const topicLabels: Readonly<Record<string, string | undefined>> = {
  ...lucide.topics,
  ...Object.fromEntries(Object.keys(emoji).map((topic) => [topic, topic])),
  other: 'Other',
}

export function iconLabel(id: string): string {
  return id.replace(/\b[a-z]/g, (letter) => letter.toUpperCase()).replaceAll('-', ' ')
}

export const choices: readonly IconChoice[] = [
  ...lucide.icons.map<IconChoice>(({ id, topics, tags, aliases }) => ({
    id,
    kind: 'lucide',
    label: iconLabel(id),
    topics: topics.length ? topics : ['other'],
    terms: [...tags, ...aliases],
  })),
  ...Object.entries(emoji).flatMap(([topic, entries]) => entries.map<IconChoice>(([glyph, label, tags]) => ({
    id: `emoji:${glyph}`,
    kind: 'emoji',
    label,
    topics: [topic],
    terms: [glyph, ...tags.split(', ')],
  }))),
]

function normalize(query: string) {
  return query.toLowerCase().replaceAll('-', ' ').replaceAll('\uFE0F', '').trim()
}

export function searchIcons(choices: readonly IconChoice[], query: string): IconChoice[] {
  const normalized = normalize(query)
  const words = normalized.split(/\s+/)
  const matches = choices.flatMap((choice) => {
    const names = [choice.label, choice.id].map(normalize)
    const terms = choice.terms.map(normalize)
    if (names.includes(normalized) || terms.includes(normalized)) return [{ choice, rank: 0 }]
    if (names.some((name) => name.includes(normalized))) return [{ choice, rank: 1 }]
    const searchable = [...names, ...terms].join(' ')
    return words.every((word) => searchable.includes(word)) ? [{ choice, rank: 2 }] : []
  })
  return matches.sort((a, b) => a.rank - b.rank).map(({ choice }) => choice)
}
