import { createHash } from 'node:crypto'
import { existsSync } from 'node:fs'
import { checkAddedEvidence } from './reference.mjs'
import { counterparts } from './counterparts.mjs'

function requireValue(value, message) {
  if (!value) throw new Error(message)
}

function names(groups, separator) {
  return Object.entries(groups ?? {}).flatMap(([prefixes, list]) =>
    prefixes.split(' ').flatMap(prefix => list.split(' ').map(name => prefix + separator + name)))
}

function surface(row) {
  return [...names(row.exports, ':'), ...names(row.fields, '.')]
}

function cover(label, actual, assigned) {
  const seen = new Set()
  const remaining = new Set(actual)
  for (const key of assigned) {
    requireValue(!seen.has(key), `duplicate ${label} assignment for ${key}`)
    seen.add(key)
    requireValue(remaining.delete(key), `stale ${label} assignment for ${key}`)
  }
  if (remaining.size) throw new Error(`Unassigned ${label}: ${[...remaining].slice(0, 12).join(', ')}`)
}

function checkEvidence(row, inventory) {
  const { id, state, rust = [], tests = [], fixtures = [] } = row
  if (state === 'done') {
    requireValue(rust.length, `${id} needs a public Rust item`)
    requireValue(tests.length, `${id} needs an independent test`)
    requireValue(fixtures.length, `${id} needs a comparison fixture`)
  } else requireValue(row.open?.trim(), `${id} needs a gap or binding reason`)
  verifyReferences({ id, rust: [...rust, ...counterparts(row).paths], tests, fixtures }, inventory)
}

function verifyReferences({ id, rust, tests, fixtures }, inventory) {
  for (const item of rust) {
    requireValue(/^[A-Za-z_]\w*(?:::\w+)*$/.test(item) && !/^(core|TokioHost)\b/.test(item),
      `${id} cannot cite ${item}`)
  }
  if (inventory.passed) {
    for (const test of tests) requireValue(inventory.passed.has(test), `${id} missing passing public test ${test}`)
  }
  for (const spec of fixtures) requireValue(inventory.fixtures.has(spec), `${id} missing fixture ${spec}`)
}

function validateGlue(glue, modules) {
  for (const row of glue) {
    requireValue(['business', 'runtime', 'compatibility', 'dead'].includes(row.kind), `Invalid kind ${row.kind}`)
    requireValue(row.modules.length && row.decision?.trim(), 'Glue needs modules and a decision or responsibility')
    const path = 'rust/core/src/' + row.core
    requireValue(existsSync(path + '.rs') || existsSync(path + '/mod.rs'), `Unknown destination ${row.core}`)
  }
  cover('glue module', modules, glue.flatMap(row => row.modules))
}

// 2026-12-31 name-by-name audit. Remove each exception as soon as the row closes.
// Only an older summary without the new evidence can move from done to partial.
const reopened = new Set(['intercept'])

// A pre-owner table could not assign methods. It may expose a new gap once, only if
// every earlier name keeps a counterpart and all newly missing members are named.
function qualified(row) {
  return Object.keys(row.for ?? {}).some(key => key.includes('.'))
}

function mappedName(item) {
  return item.slice(item.indexOf(':') + 1)
}

function ownerAudit(before, after) {
  if (!before.for || after?.state !== 'partial') return false
  const prior = new Set(surface(before).map(mappedName))
  const mapped = new Set(Object.keys(after.for ?? {}))
  for (const name of prior) if (!mapped.has(name)) return false
  const gaps = surface(after).map(mappedName).filter(name => !mapped.has(name))
  const listed = new Set(after.open?.match(/\w+\.\w+/g))
  return gaps.length > 0 && gaps.every(name => listed.has(name))
}

function priorSummary(row, exceptions, current) {
  return exceptions.has(row.id) && !Object.hasOwn(row, 'for') && current.get(row.id) === 'partial'
}

export function checkProgress(rows, previous, exceptions = reopened) {
  const current = new Map(rows.map(row => [row.id, row.state]))
  for (const id of exceptions) {
    requireValue(!current.has(id) || current.get(id) === 'partial', `Remove the audit exception for ${id}`)
  }
  const legacy = !previous.some(qualified)
  for (const row of previous) {
    if (row.state !== 'done' || current.get(row.id) === 'done') continue
    const audited = priorSummary(row, exceptions, current)
    if (legacy && ownerAudit(row, rows.find(item => item.id === row.id))) continue
    requireValue(audited, `Completion regression for ${row.id}`)
  }
}

export function validate(rows, glue, inventory) {
  if (inventory.api) cover('public API', inventory.api, rows.flatMap(surface))
  const ids = new Set()
  for (const row of rows) {
    requireValue(row.id && row.area && row.title && !ids.has(row.id), `Invalid or duplicate row ${row.id}`)
    ids.add(row.id)
    requireValue(['partial', 'missing', 'done', 'binding'].includes(row.state), `Invalid state for ${row.id}`)
    requireValue(surface(row).length, `No declaration assigned to ${row.id}`)
    checkEvidence(row, inventory)
  }
  checkProgress(rows, inventory.previous)
  validateGlue(glue, inventory.modules)
  return checkAddedEvidence(rows, glue, inventory.fixtures, surface)
}

function cell(value) {
  return value.replaceAll('|', '\\|').replaceAll('\n', ' ')
}

export function render(rows, glue) {
  const revision = createHash('sha256').update(JSON.stringify({ rows, glue })).digest('hex')
  const lines = [
    '# Rust SDK parity', '', `<!-- Source digest ${revision} -->`, '',
    'Generated from [features.json](../../rust/parity/features.json) by `node scripts/check-rust-parity.mjs --write`.',
    'See [the completion criteria](../plans/rust-parity.md) and [remaining glue](../../rust/parity/glue.json).',
    'Export keys name package directories and subpaths. Field keys append the owning type after a colon.',
    'Space-separated keys share the exact list on their right. A new declaration always needs an explicit assignment.',
    'The inventory includes native carriers, npm manifests and executables, and the private conformance testkit.',
    'Glue module paths start at the crate’s src/js_glue directory. A class describes its main responsibility.',
    'Partial rows may cite tests for the implemented subset. A binding row explains its JavaScript dependency.',
    'upgrade- compares with 0.1.19. added- records a newer option on this branch’s native package.',
    'Rust paths start at `ai_agent_sdk`. Test paths name the crate, integration target and test.',
    'Manual compaction of a plain agent session has no usage ledger and skips estimation and usage checks.',
    'A session opened by a runtime accounts for the summary and checks required usage before replacing history.',
    'Names counts exports and qualified members mapped to Rust or given an explicit JavaScript reason.',
  ]
  for (const area of new Set(rows.map(row => row.area))) {
    lines.push('', `## ${area}`, '', '| Capability | State | Names | Rust API | Tests and comparisons | Open |',
      '|---|---|---|---|---|---|')
    for (const row of rows.filter(item => item.area === area)) {
      const evidence = [...(row.tests ?? []), ...(row.fixtures ?? [])].join(', ')
      const cells = [row.title, row.state, counterparts(row).summary,
        (row.rust ?? []).join(', '), evidence, row.open ?? '']
      lines.push('| ' + cells.map(cell).join(' | ') + ' |')
    }
  }
  return lines.join('\n') + '\n'
}
