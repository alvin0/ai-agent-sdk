#!/usr/bin/env node
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { parseArgs } from 'node:util'
import { checkDocumented, checkPublic, compile, consumer } from './rust-parity/evidence.mjs'
import { counterparts } from './rust-parity/counterparts.mjs'
import { changedGlue, checkDestinations, checkMigrations } from './rust-parity/migrations.mjs'
import { render, validate } from './rust-parity/matrix.mjs'

const { values } = parseArgs({ options: {
  base: { type: 'string' }, write: { type: 'boolean' }, surface: { type: 'boolean' }, rust: { type: 'boolean' },
} })
if (values.surface && values.rust) throw new Error('Omit both selectors to run all checks')
if (values.write && (values.surface || values.rust)) throw new Error('Generate the table with both checks enabled')

const featurePath = 'rust/parity/features.json'
const tablePath = 'docs/perf/rust-parity.md'
const rows = JSON.parse(readFileSync(featurePath, 'utf8'))
const glue = JSON.parse(readFileSync('rust/parity/glue.json', 'utf8'))

function previous(ref = 'HEAD', path = featurePath) {
  const git = (...args) => execFileSync('git', args, { encoding: 'utf8' })
  if (!/^(?:HEAD|[a-f0-9]{40})$/.test(ref)) throw new Error(`Unexpected comparison ref ${ref}`)
  if (/^0+$/.test(ref) || !git('ls-tree', ref, '--', path)) return []
  return JSON.parse(git('show', ref + ':' + path))
}

function glueModules() {
  return ['core', 'native', 'wasm'].flatMap(crate => {
    const path = `rust/${crate}/src/js_glue`
    readFileSync(path + '.rs')
    return [`${crate}/js_glue.rs`, ...readdirSync(path, { recursive: true, withFileTypes: true })
      .filter(entry => entry.isFile())
      .map(entry => `${crate}/${entry.parentPath.slice(path.length + 1)}/${entry.name}`.replace('//', '/'))]
  })
}

const fixtures = new Set(readdirSync('tests/unit/rust-host').filter(file => /^(upgrade|added)-/.test(file)
  && file.endsWith('.spec.ts')).map(file => file.slice(0, -8)))
const api = values.rust ? undefined : (await import('./rust-parity/declarations.mjs')).declarations()
const inventory = { api, fixtures, modules: glueModules(), previous: previous(values.base) }
const added = validate(rows, glue, inventory)
if (values.base && !/^0+$/.test(values.base)) {
  const before = previous(values.base, 'rust/parity/glue.json')
  checkMigrations(before, glue, { changed: changedGlue(values.base), fixtures, added })
} else {
  checkDestinations(glue)
}
if (!values.surface) {
  const { library, passed } = consumer()
  validate(rows, glue, { ...inventory, passed })
  const items = [...new Set(rows.flatMap(row => row.rust ?? []))]
  const mapped = [...new Set(rows.flatMap(row => counterparts(row).paths))]
  const root = checkPublic(library, items, mapped)
  assert.throws(() => checkDocumented(root, ['Compaction::parity_removed_field']), /hidden member/)
  assert.throws(() => checkDocumented(root, ['Compaction::fact']), /hidden member/)
  // Negative control against the same compiled SDK used for the real references.
  assert.throws(() => compile(library, ['ParityDeliberatelyRemovedItem']),
    /unresolved import[^\n]*ParityDeliberatelyRemovedItem/)
}
const table = render(rows, glue)
if (values.write) writeFileSync(tablePath, table)
if (readFileSync(tablePath, 'utf8') !== table) throw new Error(`Stale ${tablePath}, regenerate with --write`)
console.log('Rust parity matrix verified')
