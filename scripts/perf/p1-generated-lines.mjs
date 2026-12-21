/** Measure executable generated host source before bundling or tree shaking.
 * Erase TypeScript and omit module linkage. A code line is not a dynamic
 * execution count. Report both the team subset and its containing module set. */
import { readdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { stripTypeScriptTypes } from 'node:module'
import { countLines, measure } from '../measure-rust-share.mjs'

const host = 'packages/core/src/internal/rust-host/'
const root = resolve(process.argv[2] ?? '.')
const audit = measure(process.cwd())
const totals = {
  handwritten: audit.packages.find(pkg => pkg.name === 'packages/core').ts.code,
  generated: 0, generatedHost: 0, team: 0, tablesAndTrees: 0,
}
const modules = {}
const generated = new Set(audit.excludedGenerated.filter(path => path.startsWith('packages/core/src/')))
const captures = directory => readdirSync(directory).filter(file => file.endsWith('.ts') && !file.endsWith('.d.ts'))
const handwritten = directory => {
  let lines = 0
  for (const file of captures(directory)) {
    const source = readFileSync(resolve(directory, file), 'utf8')
    if (source.startsWith('// @generated')) continue
    lines += countLines(source, 'js').source.code
  }
  return lines
}
// An optional comparison snapshot replaces only rust-host. All other core
// modules are unchanged in the paired ABI 176 and ABI 177 builds.
totals.handwritten += handwritten(resolve(root, host)) - handwritten(host)
for (const name of generated) if (name.startsWith(host)) generated.delete(name)
for (const file of captures(resolve(root, host))) {
  if (readFileSync(resolve(root, host, file), 'utf8').startsWith('// @generated')) generated.add(host + file)
}
for (const name of [...generated].sort()) {
  if (name.endsWith('.d.ts')) continue
  const file = name.slice(name.lastIndexOf('/') + 1)
  const source = readFileSync(name.startsWith(host) ? resolve(root, name) : name, 'utf8')
  const executable = stripTypeScriptTypes(source, { mode: 'transform' })
    .split('\n').filter(line => !/^(?:import |export (?:\{|\*))/.test(line)).join('\n')
  const lines = countLines(executable, 'js').source.code
  modules[name] = lines
  if (name.startsWith(host)) totals.generatedHost += lines
  totals.generated += lines
  if (file.startsWith('run-team-')) totals.team += lines
  if (file === 'run-entry.ts' || file === 'run-team-plan.ts') totals.tablesAndTrees += lines
}
console.log(JSON.stringify({ totals, modules }, null, 2))
