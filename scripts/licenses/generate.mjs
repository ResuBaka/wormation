import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { directory, render, sha, trademarks, verify } from './model.mjs'

const read = file => readFileSync(file, 'utf8')
const run = (cmd, ...args) => execFileSync(cmd, args, { encoding: 'utf8', maxBuffer: 128 << 20 })
const metadata = JSON.parse(run('cargo', 'metadata', '--locked', '--offline', '--format-version', '1'))
const packages = new Map(metadata.packages.map(p => [`${p.name} v${p.version}`, p]))
const version = metadata.packages.find(p => p.name === 'wormation-server').version
const own = read('LICENSE')
for (const p of metadata.packages.filter(p => !p.source)) assert.equal(p.license, 'MIT', p.name)
for (const dir of ['.', 'admin-ui', 'docs']) assert.equal(JSON.parse(read(`${dir}/package.json`)).license, 'MIT')

const components = []
const license_texts = {}
function add(ecosystem, p, shipped_in, text, notice_text, obligation_notes) {
  const { name, version, license } = p
  const id = `${ecosystem}:${name}@${version}`
  const license_text_id = 'text-' + sha(text).slice(0, 16)
  license_texts[license_text_id] = text
  const repository = (p.repository?.url ?? p.repository ?? p.homepage ?? '')
    .replace(/^git\+/, '').replace(/^github:/, 'https://github.com/').replace(/\.git$/, '')
  const authors = text.match(/^\s*(?:copyright|©) (?!notice|and permission|\[|holder)[^\n]{3,150}$/im)?.[0].trim()
    || p.authors?.join(', ') || p.author?.name || p.author || (repository && `${name} contributors (${repository})`)
  if (license === 'MPL-2.0') obligation_notes = `Unmodified MPL source: https://crates.io/api/v1/crates/${name}/${version}/download`
  components.push({ id, name, version, ecosystem, shipped_in, license, authors, repository,
    license_text_id, notice_text, obligation_notes })
}

function files(dir, pattern) {
  return readdirSync(dir, { withFileTypes: true }).filter(f => pattern.test(f.name))
    .sort((a, b) => Buffer.compare(Buffer.from(a.name), Buffer.from(b.name)))
    .map(f => f.isDirectory() ? files(join(dir, f.name), /./) : read(join(dir, f.name))).join('\n')
}
const licenses = dir => files(dir, /^(licen[cs]e|unlicense|copying)/i)
const notices = dir => files(dir, /^notice/i) || undefined
const upstream = name => read(`scripts/licenses/upstream/${name}.txt`)

// Some workspace subcrates publish no license file. Use the same locked
// project's sibling text, or an explicitly reviewed upstream copy.
function clarification(p) {
  const sibling = name => licenses(join(metadata.packages.find(x => x.name === name).manifest_path, '..'))
  if (/^(wasmtime-|cranelift-|pulley-)/.test(p.name)) return sibling('wasmtime')
  if (p.name.startsWith('jsonschema-')) return sibling('jsonschema')
  if (p.name === 'tonic-prost') return sibling('tonic')
  if (p.name === 'selectors') return sibling('cssparser')
  if (/^(base64-simd|uuid-simd|vsimd)$/.test(p.name)) return upstream('simd')
  if (p.repository === 'https://github.com/boa-dev/boa') return upstream('boa')
  if (p.name === 'tiktoken-rs') return upstream(p.name)
  if (/^(opentelemetry|rumqttc|russh|stop-token)/.test(p.name)) return upstream('apache')
  throw Error(`Missing license: ${p.name} ${p.version}`)
}

const scopes = new Map()
for (const scope of ['server', 'worker', 'code-wasm']) {
  const wasm = scope === 'code-wasm'
  const tree = run('cargo', 'tree', '--locked', '--offline', '--target', wasm ? 'wasm32-wasip2' : 'x86_64-unknown-linux-gnu',
    '-p', wasm ? 'wormation-code-plugin' : `wormation-${scope}`, '--prefix', 'none', '-e', 'normal,no-proc-macro')
  for (const line of new Set(tree.trim().split('\n'))) {
    const key = line.split(' ').slice(0, 2).join(' ')
    const p = packages.get(key)
    assert(p, `Unknown package ${key}`)
    if (!p.source) continue
    if (!scopes.has(key)) scopes.set(key, new Set())
    scopes.get(key).add(scope)
  }
}
for (const [key, shipped] of scopes) {
  const p = packages.get(key)
  const dir = join(p.manifest_path, '..')
  add(shipped.size === 1 && shipped.has('code-wasm') ? 'rust-wasm' : 'rust',
    { ...p, repository: p.repository ?? (p.name.match(/^(cranelift-|wasmtime-)/) ? 'https://github.com/bytecodealliance/wasmtime' : p.homepage),
      license: p.license?.replace(/\s*\/\s*/g, ' OR ') }, [...shipped], licenses(dir) || clarification(p), notices(dir))
}

// Vite's output graph includes lazy chunks and excludes tree-shaken build tools.
const bundled = new Set()
const { build } = await import('../../admin-ui/node_modules/vite/dist/node/index.js')
await build({ root: 'admin-ui', logLevel: 'error', build: { write: false }, plugins: [{
  name: 'notice-inventory',
  generateBundle(_, output) {
    for (const chunk of Object.values(output)) {
      if (chunk.type !== 'chunk') continue
      for (const id of Object.keys(chunk.modules)) {
        const path = id.replace(/^\0/, '').split('?')[0]
        const dir = path.match(/^(.+\/node_modules\/(?:@[^/]+\/)?[^/]+)/)?.[1]
        if (dir && existsSync(`${dir}/package.json`)) bundled.add(realpathSync(dir))
      }
    }
  },
}] })
// Vue's ESM facade can disappear from chunk.modules after re-export resolution.
for (const name of ['vue', 'tailwindcss', 'tw-animate-css']) bundled.add(realpathSync(`admin-ui/node_modules/${name}`))
const prod = JSON.parse(run('pnpm', '-C', 'admin-ui', 'licenses', 'list', '--prod', '--json'))
const paths = new Set(Object.values(prod).flatMap(group => group.flatMap(p => p.paths.map(path => realpathSync(path)))))
const seen = new Set()
for (const dir of bundled) {
  const p = JSON.parse(read(`${dir}/package.json`))
  assert(paths.has(dir) || p.name === 'tw-animate-css', `Review bundled dev dependency ${p.name}`)
  const key = `${p.name}@${p.version}`
  if (seen.has(key)) continue
  seen.add(key)
  let text = licenses(dir)
  if (p.name === '@bufbuild/protobuf' || p.name.startsWith('@connectrpc/')) {
    const header = read(`${dir}/dist/esm/index.js`).split('\n')[0].slice(3)
    text = `${header}\n${upstream(p.name === '@bufbuild/protobuf' ? 'protobuf' : 'connect')}`
    if (p.name === '@bufbuild/protobuf') text += '\n' + read(`${dir}/dist/esm/wire/varint.js`).split('/**')[0]
  }
  add('npm', p, ['admin-ui'], text, notices(dir))
  if (p.name === '@lucide/vue') {
    assert(text === read(`${directory}/lucide.txt`) && text.includes('2026 Lucide Icons and Contributors')
      && text.includes('2013-present Cole Bemis') && text.includes('derived from the Feather project'), 'Stale Lucide/Feather notice')
    add('asset', { ...p, name: 'Lucide Icons & Feather Icons', license: 'ISC AND MIT' }, ['admin-ui'], text)
  }
}
assert(components.some(c => c.name === '@lucide/vue'))
add('asset', { name: 'shadcn-vue', version: 'vendored', license: 'MIT', repository: 'https://github.com/unovue/shadcn-vue' }, ['admin-ui'], upstream('shadcn-vue'))
const brands = readdirSync('admin-ui/src/lib/brand-icons/svg').filter(f => f.endsWith('.svg')).sort()
add('asset', { name: 'Wormation brand icons and emoji catalog', version, license: 'MIT' }, ['admin-ui'], own, undefined, `${trademarks} ${brands.join(', ')}`)

components.sort((a, b) => Buffer.compare(Buffer.from(a.id), Buffer.from(b.id)))
const model = { schema_version: 1, wormation_version: version, wormation_license: 'MIT', wormation_license_text: own,
  generated_from: Object.fromEntries(['Cargo.lock', 'pnpm-lock.yaml'].map(path => [path, sha(read(path))])),
  components, license_texts: Object.fromEntries(Object.entries(license_texts).sort(([a], [b]) => a.localeCompare(b))) }
const text = render(model)
model.notice_sha256 = sha(text)
verify(model, text, own)
for (const [file, content] of [['THIRD_PARTY_LICENSES.txt', text], ['third-party-licenses.json', JSON.stringify(model) + '\n']]) {
  const path = `${directory}/${file}`
  if (process.argv.includes('--check')) assert(read(path) === content, `Stale ${path}; run just licenses-generate`)
  else writeFileSync(path, content)
  console.log(sha(content), file, components.length, 'components')
}
