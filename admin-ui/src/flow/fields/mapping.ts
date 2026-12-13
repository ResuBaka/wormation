import type { InjectionKey, Ref } from 'vue'
import { credentialClient } from '@/api/client'
import type { Config } from '../schema'
import { fieldSegment } from '../dataMapping'

export type Field = { path: string[]; type: string; conversion?: string; required?: boolean; generated?: boolean; hasDefault?: boolean; nullable?: boolean }
export type Table = { id: string; name: string; config: Config; direction: 'source' | 'target' }
export const mappingContext: InjectionKey<Readonly<Ref<{ flowId: string; tables: Table[]; unconfiguredOutputs: string[] }>>> = Symbol('mapping')
export type Rule = { to: string[]; from?: string[]; expr?: string; literal?: unknown; type?: string; missing?: string; null?: string; fallback?: unknown }
export type Candidate = { rule: Rule; reason: string; selected: boolean }
export const casts = ['copy', 'string', 'integer', 'decimal-string', 'boolean']
export function targetRuleDefaults(field: Field): Rule {
  return field.conversion ? { to: field.path, type: field.conversion } : { to: field.path }
}
export const key = (path: string[]) => JSON.stringify(path)
export const label = (path: string[]) => path.map(fieldSegment).join('').replace(/^\./, '')
export const record = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v)
const path = (v: unknown): v is string[] => Array.isArray(v) && !!v.length && v.every(p => typeof p === 'string' && !!p)
export function isField(v: unknown): v is Field {
  return record(v) && path(v.path) && typeof v.type === 'string'
    && (v.conversion === undefined || (typeof v.conversion === 'string' && casts.includes(v.conversion)))
    && ['generated', 'required', 'hasDefault', 'nullable'].every(k => v[k] === undefined || typeof v[k] === 'boolean')
}
export function isRule(v: unknown): v is Rule {
  return record(v) && path(v.to) && (v.from === undefined || path(v.from))
    && ['type', 'missing', 'null', 'expr'].every(k => v[k] === undefined || typeof v[k] === 'string')
}

export function discover(rows: unknown[]): Field[] {
  const found = new Map<string, Field>()
  function visit(value: unknown, parent: string[]) {
    if (!record(value) || parent.length >= 32) return
    for (const [name, child] of Object.entries(value)) {
      if (found.size >= 512) break
      if (!name) continue
      const path = [...parent, name]
      const type = child === null ? 'unknown' : Array.isArray(child) ? 'array' : typeof child
      const previous = found.get(key(path))
      if (!previous) found.set(key(path), { path, type })
      else if (previous.type !== type) previous.type = 'unknown'
      visit(child, path)
    }
  }
  for (const row of rows.slice(0, 10)) visit(row, [])
  return [...found.values()]
}

function family(type: string) {
  const name = type.toLowerCase().split('(')[0] ?? ''
  if (['varchar','text','char','character varying','character','string','longtext'].includes(name)) return 'string'
  if (['int','integer','int4'].includes(name)) return 'integer'
  if (['bool','boolean'].includes(name)) return 'boolean'
  return name
}
const normalized = (name: string) => name.toLowerCase().replace(/[_ -]/g, '')
export function matchFields(sources: Field[], targets: Field[], rules: Rule[]) {
  const candidates: Candidate[] = []
  const issues = new Map<string, string>()
  const used = new Set(rules.map(r => key(r.to)))
  for (const target of targets) {
    const id = key(target.path)
    if (target.generated || used.has(id) || target.type === 'object') continue
    const exact = sources.filter(f => key(f.path) === id)
    const near = sources.filter(f => normalized(f.path.at(-1) ?? '') === normalized(target.path.at(-1) ?? ''))
    const sameParent = near.filter(f => key(f.path.slice(0,-1).map(normalized)) === key(target.path.slice(0,-1).map(normalized)))
    const matches = exact.length ? exact : sameParent.length ? sameParent : near
    if (matches.length > 1) { issues.set(id, 'Ambiguous'); continue }
    const source = matches[0]
    if (!source) continue
    const compatible = target.conversion === 'copy' || (family(source.type) === family(target.type) && target.type !== 'unknown')
    if (!compatible) issues.set(id, 'Check types')
    candidates.push({ rule: { from: source.path, ...targetRuleDefaults(target) }, selected: compatible,
      reason: `${exact.length ? 'Exact path' : 'Normalized name'} · ${source.type} → ${target.type}` })
  }
  return { candidates, issues }
}

export function aiCandidates(input: unknown, sources: Field[], targets: Field[]): Candidate[] {
  if (!Array.isArray(input)) throw new Error('Invalid suggestions')
  const seen = new Set<number>()
  return input.map((item: unknown) => {
    if (!record(item) || typeof item.source !== 'number' || typeof item.target !== 'number'
      || typeof item.reason !== 'string' || typeof item.transform !== 'string' || !casts.includes(item.transform)
      || seen.has(item.target)) {
      throw new Error('Invalid field suggestion')
    }
    const source = sources[item.source]
    const target = targets[item.target]
    if (!source || !target || target.generated) throw new Error('Invalid field suggestion')
    seen.add(item.target)
    return { selected: false, reason: item.reason, rule: { from: source.path, to: target.path, type: target.conversion ?? item.transform } }
  })
}

export async function tableFields(table: Table, signal: AbortSignal): Promise<Field[]> {
  const { credential, namespace, relation } = table.config
  if (typeof credential !== 'string' || typeof namespace !== 'string' || typeof relation !== 'string') {
    throw new Error('Choose a credential, namespace and table in the database node first.')
  }
  const fields: Field[] = []
  let offset = 0
  const options = { signal, timeoutMs: 12000 }
  while (!signal.aborted) {
    const { jobId } = await credentialClient.beginDatabaseCatalog({ credentialId: credential, namespace, relation, limit: 50, offset }, options)
    const deadline = Date.now() + 15000
    while (true) {
      const job = await credentialClient.getDatabaseCatalog({ jobId }, options)
      if (job.status === 'failed') throw new Error(job.error || 'Could not load columns')
      if (job.status === 'succeeded') {
        for (const name of job.names) {
          const meta = job.columns.find(c => c.name === name)
          fields.push(meta ? { path: [name], type: meta.nativeType, generated: meta.generated, nullable: meta.nullable,
            required: !meta.nullable && !meta.hasDefault && !meta.generated, hasDefault: meta.hasDefault } : { path: [name], type: 'unknown' })
        }
        if (fields.length > 512) throw new Error('More than 512 columns. Define the desired fields manually.')
        if (job.nextOffset === undefined) return fields
        offset = job.nextOffset
        break
      }
      if (signal.aborted || Date.now() >= deadline) throw new Error('Catalog request cancelled or timed out')
      await new Promise(resolve => setTimeout(resolve, 350))
    }
  }
  return []
}
