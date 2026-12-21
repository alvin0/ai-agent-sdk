#!/usr/bin/env node
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { reviewedBaseline } from './public-api-intentional.mjs'
import parser from './eslint-tooling/parser.mjs'

if (process.argv.length !== 3) throw new Error('Usage: node scripts/check-public-api.mjs <built baseline worktree>')

const baseline = resolve(process.argv[2])
const candidate = process.cwd()
const failures = []
const privateChanges = new Map()
const parsedDeclarations = new Map()
const comparedDeclarations = new Set()
const packageCounts = { packages: 0, runtime: 0, variants: 0, types: 0, json: 0, valueNames: 0 }
const conditionSets = [
  ['node', 'import', 'default'],
  ['bun', 'node', 'import', 'default'],
  ['browser', 'import', 'default'],
  ['edge-light', 'import', 'default'],
  ['deno', 'import', 'default'],
  ['worker', 'import', 'default'],
  ['import', 'default'],
  ['workerd', 'worker', 'import', 'default'],
]
const declarationImportTypes = new Set([
  'ImportDeclaration', 'ExportNamedDeclaration', 'ExportAllDeclaration', 'TSImportType',
])

function snapshotPackages(workspace) {
  const directory = join(workspace, 'packages')
  return new Map(readdirSync(directory, { withFileTypes: true })
    .filter(entry => entry.isDirectory())
    .map(entry => {
      const root = join(directory, entry.name)
      const manifest = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'))
      return [manifest.name, { root, manifest }]
    }))
}

function sortedValues(values) {
  return [...values].sort()
}

function compareNames(label, expected, actual) {
  if (JSON.stringify(expected) !== JSON.stringify(actual)) {
    const removed = expected.filter(name => !actual.includes(name))
    const added = actual.filter(name => !expected.includes(name))
    failures.push(`${label} changed. Removed ${JSON.stringify(removed)}. Added ${JSON.stringify(added)}.`)
  }
}

function conditionTarget(exports, conditions) {
  if (typeof exports === 'string') return exports
  for (const [name, value] of Object.entries(exports ?? {})) {
    if (!conditions.includes(name)) continue
    const target = conditionTarget(value, conditions)
    if (target !== undefined) return target
  }
  return undefined
}

function targetPath(pkg, exports, conditions) {
  const target = conditionTarget(exports, conditions)
  if (target === undefined) throw new Error(`${pkg.manifest.name} has no target for ${conditions.join(', ')}`)
  return join(pkg.root, target)
}

async function runtimeModuleNames(path) {
  return sortedValues(Object.keys(await import(pathToFileURL(path).href)))
}

async function staticWasmFacadeNames(path) {
  const ast = parser.parse(readFileSync(path, 'utf8'), { sourceType: 'module' })
  const exports = ast.body.filter(node => node.type === 'ExportAllDeclaration' && node.exported === null)
  const inits = ast.body.filter(node => node.type === 'ImportDeclaration' && node.specifiers.length === 0)
  const source = exports[0]?.source.value
  if (exports.length !== 1 || inits.length !== ast.body.length - 1 || !source?.startsWith('.')) {
    throw new Error(`${path} must re-export exactly one JavaScript module after side-effect imports`)
  }
  const names = await runtimeModuleNames(resolve(dirname(path), source))
  return names.filter(name => name !== 'default')
}

async function compareRuntimeNames(previous, next, subpath) {
  const before = previous.manifest.exports[subpath]
  const after = next.manifest.exports[subpath]
  const expected = await runtimeModuleNames(targetPath(previous, before, conditionSets[0]))
  const label = `${next.manifest.name} ${subpath}`
  const variants = new Set(conditionSets.map(conditions => targetPath(next, after, conditions)))
  for (const path of variants) {
    const target = relative(next.root, path)
    const names = ['dist-edge', 'dist-edge-light'].includes(dirname(target))
      ? await staticWasmFacadeNames(path)
      : await runtimeModuleNames(path)
    compareNames(`${label} (${target})`, expected, names)
  }
  packageCounts.runtime += 1
  packageCounts.variants += variants.size
  packageCounts.valueNames += expected.length
}

function trackPrivateClassMembers(body, facts) {
  const members = body.body.filter(member => member.kind !== 'constructor'
    && (member.accessibility === 'private' || member.key?.type === 'PrivateIdentifier'))
  if (members.length === 0) return
  for (const member of members) facts.privateRanges.push(member.range)
  const instance = members.some(member => !member.static)
  const staticMembers = members.some(member => member.static)
  facts.classBrands.set(body.range[0], `class-brand(instance=${instance},static=${staticMembers})`)
}

function inspectDeclaration(node, facts) {
  if (node === null || typeof node !== 'object') return
  if (node.type === 'ClassBody') trackPrivateClassMembers(node, facts)
  if (declarationImportTypes.has(node.type) && typeof node.source?.value === 'string') {
    const reference = node.source
    if (reference.value.startsWith('.')) facts.references.set(reference.range[0], reference.value)
  }
  for (const child of Object.values(node)) inspectDeclaration(child, facts)
}

// Bundling can change the order of adjacent declaration imports that bind names.
function declarationSource(source, statements) {
  let output = ''
  let offset = 0
  const imports = []
  for (const statement of [...statements, undefined]) {
    if (statement?.type === 'ImportDeclaration' && statement.specifiers.length > 0) {
      imports.push(statement.range)
      continue
    }
    if (imports.length < 2) {
      imports.length = 0
      continue
    }
    const sorted = imports.map(([start, end]) => source.slice(start, end)).sort()
    for (const [index, [start, end]] of imports.entries()) {
      output += source.slice(offset, start) + sorted[index]
      offset = end
    }
    imports.length = 0
  }
  return output + source.slice(offset)
}

function parseDeclaration(path, reviewed) {
  if (reviewed === undefined && parsedDeclarations.has(path)) return parsedDeclarations.get(path)
  const raw = reviewed ?? readFileSync(path, 'utf8')
  const options = { sourceType: 'module', range: true, tokens: true }
  const originalAst = parser.parse(raw, options)
  const source = declarationSource(raw, originalAst.body)
  const ast = source === raw ? originalAst : parser.parse(source, options)
  const facts = { privateRanges: [], references: new Map(), classBrands: new Map() }
  inspectDeclaration(ast.body, facts)
  const imports = []
  const tokens = []
  for (const token of ast.tokens) {
    const [start, end] = token.range
    if (facts.privateRanges.some(range => range[0] <= start && end <= range[1])) continue
    const reference = facts.references.get(start)
    if (reference !== undefined) imports.push(reference)
    tokens.push(reference === undefined ? token.value : '\u0000relative-import')
    const brand = facts.classBrands.get(start)
    if (brand !== undefined) tokens.push(brand)
  }
  const privateMembers = facts.privateRanges.map(([start, end]) => source.slice(start, end))
  const parsed = { tokens, imports, privateMembers }
  if (reviewed === undefined) parsedDeclarations.set(path, parsed)
  return parsed
}

function resolveDeclaration(parent, module) {
  const target = resolve(dirname(parent), module)
  const declaration = target.replace(/\.(?:[cm]?js)$/, extension => extension.replace('js', 'ts').replace('.', '.d.'))
  const resolved = [declaration, `${target}.d.ts`, join(target, 'index.d.ts')]
    .find(path => /\.d\.[cm]?ts$/.test(path) && existsSync(path))
  if (resolved === undefined) throw new Error(`Missing declaration ${module} from ${parent}`)
  return resolved
}

function firstDifference(before, after) {
  const count = Math.max(before.length, after.length)
  for (let index = 0; index < count; index += 1) {
    if (before[index] !== after[index]) return index
  }
  return -1
}

function snippet(tokens, index) {
  return tokens.slice(Math.max(index - 4, 0), index + 5).join(' ')
}

function compareDeclarations(previousPath, nextPath) {
  const key = JSON.stringify([previousPath, nextPath])
  if (comparedDeclarations.has(key)) return
  comparedDeclarations.add(key)
  let previous = parseDeclaration(previousPath)
  const next = parseDeclaration(nextPath)
  const label = relative(candidate, nextPath)
  if (firstDifference(previous.tokens, next.tokens) !== -1) {
    const pkg = '@alvin0/ai-agent-sdk-core'
    const core = originalPackages.get(pkg)
    const current = currentPackages.get(pkg)
    if (core && current) {
      const file = relative(core.root, previousPath).replaceAll('\\', '/')
      if (resolve(current.root, file) === nextPath) {
        const source = readFileSync(previousPath, 'utf8')
        const expanded = reviewedBaseline(pkg, file, source)
        if (expanded !== source) previous = parseDeclaration(previousPath, expanded)
      }
    }
  }
  const mismatch = firstDifference(previous.tokens, next.tokens)
  if (mismatch !== -1) {
    const before = snippet(previous.tokens, mismatch)
    const after = snippet(next.tokens, mismatch)
    failures.push(`${label} public declaration differs near ${JSON.stringify(before)} → ${JSON.stringify(after)}`)
    return
  }
  if (firstDifference(previous.privateMembers, next.privateMembers) !== -1) {
    const removed = previous.privateMembers.filter(member => !next.privateMembers.includes(member))
    const added = next.privateMembers.filter(member => !previous.privateMembers.includes(member))
    privateChanges.set(label, { removed, added })
  }
  for (const [index, specifier] of previous.imports.entries()) {
    compareDeclarations(resolveDeclaration(previousPath, specifier), resolveDeclaration(nextPath, next.imports[index]))
  }
}

async function compareEntry(previous, next, subpath) {
  const previousTarget = previous.manifest.exports[subpath]
  const nextTarget = next.manifest.exports[subpath]
  if (typeof previousTarget === 'string' && previousTarget.endsWith('.json')) {
    const target = targetPath(next, nextTarget, ['import', 'default'])
    JSON.parse(readFileSync(target, 'utf8'))
    packageCounts.json += 1
    return
  }
  await compareRuntimeNames(previous, next, subpath)
  compareDeclarations(targetPath(previous, previousTarget, ['types']), targetPath(next, nextTarget, ['types']))
  packageCounts.types += 1
}

const originalPackages = snapshotPackages(baseline)
const currentPackages = snapshotPackages(candidate)
compareNames('Original package names', sortedValues(originalPackages.keys()), sortedValues(currentPackages.keys()))
for (const [name, previous] of originalPackages) {
  const next = currentPackages.get(name)
  if (next === undefined) continue
  packageCounts.packages += 1
  const expected = sortedValues(Object.keys(previous.manifest.exports))
  const actual = sortedValues(Object.keys(next.manifest.exports))
  compareNames(`${name} public entrypoints`, expected, actual)
  for (const field of ['type', 'main', 'types', 'engines', 'bin']) {
    if (JSON.stringify(previous.manifest[field]) !== JSON.stringify(next.manifest[field])) {
      failures.push(`${name} changed package.json ${field}`)
    }
  }
  for (const subpath of expected.filter(subpath => actual.includes(subpath))) {
    await compareEntry(previous, next, subpath)
  }
}

for (const [label, changes] of privateChanges) {
  console.log(`Private declaration changes — ${label}: ${JSON.stringify(changes)}`)
}
if (failures.length > 0) {
  for (const failure of failures) console.error(`- ${failure}`)
  process.exitCode = 1
} else {
  const { packages, runtime, types, json, variants, valueNames } = packageCounts
  console.log(
    `Public API parity passed across ${packages} packages, ${runtime} JS export entries (${variants} target variants, `
    + `${valueNames} value names), ${types} type entries, ${comparedDeclarations.size} recursive declaration pairs, `
    + `and ${json} JSON exports. ${privateChanges.size} declaration files changed private class members.`,
  )
}
