#!/usr/bin/env node
// Print the numeric part of a slice report. Agents write only the narrative;
// reviewers rerun this script to verify every number.
//
//   node scripts/perf/slice-report.mjs --base <rev> [--head <rev>] [--counts <file.json>] [--json]
//
// Without --head the current working tree is measured. --counts takes the JSON
// written by the deterministic crossing probe; it is compared with
// docs/perf/crossing-ceilings.json when that file exists.
import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const args = process.argv.slice(2)
const option = name => { const i = args.indexOf(name); return i < 0 ? undefined : args[i + 1] }
const root = resolve(fileURLToPath(new URL('../..', import.meta.url)))
const git = (...a) => execFileSync('git', a, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 })
const base = option('--base')
if (!base) { console.error('usage: slice-report.mjs --base <rev> [--head <rev>] [--counts <file>] [--json]'); process.exit(2) }
const head = option('--head')

async function measureAt(rev) {
  if (!rev) return (await import(pathToFileURL(join(root, 'scripts/measure-core-debt.mjs')).href)).measureCoreDebt(root)
  const dir = mkdtempSync(join(tmpdir(), 'slice-report-'))
  try {
    execFileSync('bash', ['-c', 'git archive "$1" | tar -x -C "$2"', '_', rev, dir], { cwd: root, maxBuffer: 1 << 28 })
    return (await import(pathToFileURL(join(dir, 'scripts/measure-core-debt.mjs')).href)).measureCoreDebt(dir)
  } finally { rmSync(dir, { recursive: true, force: true }) }
}

const before = await measureAt(base)
const after = await measureAt(head)
const files = report => new Map([...report.allowed, ...report.outstanding].map(item => [item.file, item.lines]))
const was = files(before), now = files(after)
const deleted = [...was.keys()].filter(file => !now.has(file)).sort()
const added = [...now.keys()].filter(file => !was.has(file)).sort()
const allowedBefore = new Set(before.allowed.map(item => item.file))
const allowedAfter = new Set(after.allowed.map(item => item.file))
const allowlistAdded = [...allowedAfter].filter(file => !allowedBefore.has(file) && was.has(file)).sort()
const allowlistRemoved = [...allowedBefore].filter(file => !allowedAfter.has(file) && now.has(file)).sort()
const range = head ? [base, head] : [base]
const changed = git('diff', '--name-only', ...range, '--', '.', ':(exclude)packages/*/dist-*', ':(exclude)docs').split('\n').filter(Boolean)
const tests = changed.filter(file => file.startsWith('tests/'))

let crossings
const countsFile = option('--counts')
if (countsFile) {
  const counts = JSON.parse(readFileSync(countsFile, 'utf8'))
  const ceilingsFile = join(root, 'docs/perf/crossing-ceilings.json')
  const ceilings = existsSync(ceilingsFile) ? JSON.parse(readFileSync(ceilingsFile, 'utf8')) : {}
  crossings = Object.entries(counts).map(([workload, value]) => {
    const limit = ceilings[workload]
    const over = limit && ['native', 'wasm'].some(k => value[k] !== undefined && limit[k] !== undefined && value[k] > limit[k])
    return { workload, ...value, ceiling: limit, over: Boolean(over) }
  })
}

const result = {
  base, head: head ?? 'worktree',
  core: { before: before.core, after: after.core, delta: after.core - before.core },
  deletedFiles: deleted, addedFiles: added,
  debt: { before: before.debt, after: after.debt, delta: after.debt - before.debt },
  allowlist: { added: allowlistAdded, removed: allowlistRemoved },
  changedFiles: changed.length, changedTests: tests,
  crossings,
}
if (args.includes('--json')) console.log(JSON.stringify(result, null, 2))
else {
  const list = items => items.length ? items.join(', ') : 'none'
  console.log(`Base: ${base}   Head: ${result.head}`)
  console.log(`Handwritten core TS: ${before.core} → ${after.core} (${result.core.delta >= 0 ? '+' : ''}${result.core.delta})   Files deleted: ${deleted.length}   Files added: ${added.length}`)
  console.log(`Debt (secondary): ${before.debt} → ${after.debt} (${result.debt.delta >= 0 ? '+' : ''}${result.debt.delta})`)
  console.log(`Allowlist added: ${list(allowlistAdded)}   Allowlist removed: ${list(allowlistRemoved)}`)
  console.log(`Changed files: ${changed.length}   Changed tests: ${tests.length}`)
  if (deleted.length) console.log(`Deleted: ${list(deleted)}`)
  if (crossings) for (const row of crossings)
    console.log(`Crossings ${row.workload}: native ${row.native ?? '-'} / WASM ${row.wasm ?? '-'}${row.ceiling ? ` (ceiling ${row.ceiling.native ?? '-'} / ${row.ceiling.wasm ?? '-'})` : ''}${row.over ? '  OVER CEILING' : ''}`)
  if (allowlistAdded.length) console.log('NOTE: allowlist additions need a separate reviewer approval step.')
}
if (crossings?.some(row => row.over)) process.exitCode = 3
