// Fails if a production dependency of the Admin UI is not under an allowed
// (OSI-approved) license. Usage: pnpm licenses list --prod --json | node scripts/check-licenses.mjs
const ALLOWED = new Set([
  '0BSD', 'Apache-2.0', 'BSD-2-Clause', 'BSD-3-Clause', 'BlueOak-1.0.0', 'ISC', 'MIT', 'MPL-2.0',
  '(Apache-2.0 AND BSD-3-Clause)', '(MPL-2.0 OR Apache-2.0)',
])

let input = ''
for await (const chunk of process.stdin) input += chunk
const byLicense = JSON.parse(input)
const tooling = new Map([
  ['Python-2.0', 'argparse'], ['LGPL-3.0+', 'cache-directory'],
  ['EPL-2.0 OR GPL-3.0-or-later', 'elkjs'], ['(MIT AND Zlib)', 'pako'],
  ['Unlicense', 'robust-predicates'], ['(MIT AND BSD-3-Clause)', 'sha.js'],
])
function reviewed(license, pkg) {
  if (!process.argv.includes('--workspace')) return false
  if (license === 'Unknown' && pkg.name === 'khroma') {
    return pkg.paths.every(path => readFileSync(`${path}/readme.md`, 'utf8').includes('MIT © Fabio Spampinato, Andrew Maney'))
  }
  return tooling.get(license) === pkg.name
}
import { readFileSync } from 'node:fs'
const bad = Object.entries(byLicense).filter(([license, pkgs]) => !ALLOWED.has(license) && !pkgs.every(pkg => reviewed(license, pkg)))
for (const [license, pkgs] of bad) {
  console.error(`not allowed: ${license}: ${pkgs.map((p) => p.name).join(', ')}`)
}
const total = Object.values(byLicense).reduce((n, pkgs) => n + pkgs.length, 0)
console.log(`${total} packages checked, ${bad.length} disallowed license(s)`)
process.exit(bad.length ? 1 : 0)
