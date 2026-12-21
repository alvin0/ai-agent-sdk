#!/usr/bin/env node
// Integration smoke only. Run once without --record to check the previous
// integration, then with --record to advance the baseline on a clean run.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { loadSdk } from './p1-agent-ab.mts'
import { fixture } from './offline-cases.mjs'

const root = fileURLToPath(new URL('../..', import.meta.url))
const cases = { 'agent-3x4': 3, 'team-3': 3, 'program-4': 5, 'tool-dispatch': 32, 'history-128': 10, embedMany: 8 }
const rounds = Number(process.env.P1_AGENT_ROUNDS ?? 5)
assert(Number.isSafeInteger(rounds) && rounds > 0, 'P1_AGENT_ROUNDS must be a positive integer')

async function sample(backend, prior) {
  globalThis.fetch = () => { throw new Error('offline fixture attempted fetch') }
  const sdk = await loadSdk(backend, undefined, prior)
  const times = {}
  for (const [name, iterations] of Object.entries(cases)) {
    const job = await fixture(name, sdk, prior ?? root)
    try {
      const rows = []
      for (let round = -1; round < rounds; round++) {
        let total = 0
        for (let i = 0; i < iterations; i++) {
          const start = performance.now()
          const result = await job.measure()
          total += performance.now() - start
          job.check(result)
        }
        if (round >= 0) rows.push(total / iterations)
      }
      rows.sort((a, b) => a - b)
      times[name] = (rows[Math.floor((rounds - 1) / 2)] + rows[Math.floor(rounds / 2)]) / 2
    } finally {
      await job.close()
    }
  }
  console.log(JSON.stringify(times))
}

function compare() {
  const { values } = parseArgs({ options: {
    record: { type: 'boolean' }, prior: { type: 'string' }, baseline: { type: 'string' },
  } })
  const path = resolve(values.baseline ?? resolve(root, 'docs/perf/p1-smoke.json'))
  const before = values.record && !existsSync(path) ? null : JSON.parse(readFileSync(path, 'utf8'))
  const current = {}
  let regressed = false
  for (const backend of ['native', 'wasm']) {
    const args = [fileURLToPath(import.meta.url), '--worker', backend]
    if (values.prior) args.push(resolve(values.prior))
    const times = JSON.parse(execFileSync(process.execPath, args, { timeout: 270000 }))
    current[backend] = times
    for (const name of Object.keys(cases)) {
      const value = times[name]
      const previous = before ? before[backend][name] : value
      assert(Number.isFinite(previous) && previous > 0 && Number.isFinite(value) && value > 0, name)
      const ratio = value / previous
      if (ratio > 1.5) regressed = true
      console.log(backend, name, value.toFixed(4), 'ms/op', before ? ratio.toFixed(3) + 'x' : 'initial', ratio > 1.5 ? 'REGRESSION' : '')
    }
  }
  if (regressed) process.exitCode = 1
  else if (values.record) {
    const temp = path + '.' + process.pid + '.tmp'
    writeFileSync(temp, JSON.stringify(current, null, 2) + '\n')
    renameSync(temp, path)
  }
}

if (process.argv[2] === '--worker') await sample(...process.argv.slice(3))
else compare()
