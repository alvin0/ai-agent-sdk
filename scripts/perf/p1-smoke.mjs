#!/usr/bin/env node
// node scripts/perf/p1-smoke.mjs --prior ARCHIVE [--record]
// Stored results are evidence only. Every comparison measures both carriers.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { renameSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { loadSdk } from './p1-agent-ab.mts'
import { fixture } from './offline-cases.mjs'

const root = fileURLToPath(new URL('../..', import.meta.url))
// The 8 steps of agent-8x12 show a cost that grows with the history of a run.
const cases = { 'agent-3x4': 3, 'agent-8x12': 1, 'team-3': 3, 'program-4': 5, 'tool-dispatch': 32, 'history-128': 10, embedMany: 8,
  'append-128': 4, 'batch-2048': 1, 'stream-2000': 1 }
const rounds = Number(process.env.P1_AGENT_ROUNDS ?? 5)
assert(Number.isSafeInteger(rounds) && rounds > 0, 'P1_AGENT_ROUNDS must be a positive integer')

function median(rows) {
  const sorted = rows.toSorted((a, b) => a - b)
  return (sorted[Math.floor((rows.length - 1) / 2)] + sorted[Math.floor(rows.length / 2)]) / 2
}

async function batch(job, iterations) {
  let total = 0
  for (let i = 0; i < iterations; i++) {
    const start = performance.now()
    const result = await job.measure()
    total += performance.now() - start
    job.check(result)
  }
  assert(Number.isFinite(total) && total > 0)
  return total / iterations
}

async function sample(backend, prior) {
  assert(prior, 'Missing --prior archive')
  globalThis.fetch = () => { throw new Error('offline fixture attempted fetch') }
  const control = await loadSdk(backend, undefined, prior)
  const candidate = await loadSdk(backend)
  const times = {}
  for (const [name, iterations] of Object.entries(cases)) {
    const jobs = []
    try {
      jobs.push(await fixture(name, control, prior))
      jobs.push(await fixture(name, candidate, root))
      assert.equal(jobs[0].expected, jobs[1].expected, name)
      const pairs = []
      for (let round = -2; round < rounds; round++) {
        const pair = []
        for (const side of round % 2 ? [1, 0] : [0, 1]) {
          pair[side] = await batch(jobs[side], iterations)
        }
        if (round >= 0) pairs.push(pair)
      }
      times[name] = {
        prior: median(pairs.map(([a]) => a)),
        current: median(pairs.map(([, b]) => b)),
        ratio: median(pairs.map(([a, b]) => b / a)),
        pairs,
      }
    } finally {
      await Promise.all(jobs.map(job => job.close()))
    }
  }
  console.log(JSON.stringify(times))
}

function compare() {
  const { values } = parseArgs({ options: {
    record: { type: 'boolean' }, prior: { type: 'string' }, baseline: { type: 'string' },
  } })
  assert(values.prior, 'Usage: node scripts/perf/p1-smoke.mjs --prior ARCHIVE [--record]')
  const current = {}
  let regressed = false
  for (const backend of ['native', 'wasm']) {
    const args = [fileURLToPath(import.meta.url), '--worker', backend, resolve(values.prior)]
    current[backend] = JSON.parse(execFileSync(process.execPath, args, { timeout: 270000 }))
    for (const [name, { prior, current: value, ratio }] of Object.entries(current[backend])) {
      if (ratio > 1.5) regressed = true
      console.log(backend, name, prior.toFixed(4), '→', value.toFixed(4), 'ms/op', ratio.toFixed(3) + 'x', ratio > 1.5 ? 'REGRESSION' : '')
    }
  }
  if (regressed) process.exitCode = 1
  if (values.record) {
    const path = resolve(values.baseline ?? resolve(root, 'docs/perf/p1-smoke.json'))
    const temp = path + '.' + process.pid + '.tmp'
    writeFileSync(temp, JSON.stringify(current, null, 2) + '\n')
    renameSync(temp, path)
  }
}

if (process.argv[2] === '--worker') await sample(...process.argv.slice(3))
else compare()
