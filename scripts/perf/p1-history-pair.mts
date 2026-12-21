// Native history-4096 diagnostic. Both roots need the same P1 runner,
// packages/core/dist, sdk.node and the platform SDK link under rust/npm.
// Run with node --experimental-transform-types scripts/perf/p1-history-pair.mts A B
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import outputs from './arch16/outputs.json' with { type: 'json' }

const [, , parent, candidate] = process.argv
assert(parent && candidate, 'Expected parent and candidate archive roots')
const roots = [resolve(parent), resolve(candidate)] as const
const runner = (root: string) => resolve(root, 'scripts/perf/p1-agent-ab.mts')
const source = readFileSync(new URL('./p1-agent-ab.mts', import.meta.url))
for (const root of roots) assert(source.equals(readFileSync(runner(root))), 'P1 runner mismatch')

function median(values: number[]) {
  const sorted = values.toSorted((a, b) => a - b)
  return (sorted[Math.floor((sorted.length - 1) / 2)]! + sorted[Math.floor(sorted.length / 2)]!) / 2
}

const name = 'history-4096'
const runs = []
// --host-pair alternates the first timed side and reverses module load order,
// but creates and warms the "before" fixture first regardless of that order.
// Cross both factors in fresh processes. Keep every pair, including GC pauses.
for (let block = 0; block < 3; block++) {
  for (const [left, right, order] of [
    [0, 1, 'before'], [1, 0, 'before'], [1, 0, 'after'], [0, 1, 'after'],
  ] as const) {
    const raw = execFileSync(process.execPath, [
      '--experimental-transform-types', runner(roots[right]), '--host-pair',
      'native', roots[left], order, name,
    ], { encoding: 'utf8', env: { ...process.env, P1_AGENT_ROUNDS: '24', P1_AGENT_WARMUPS: '90' } })
    const row = JSON.parse(raw)[name] as { before: number[]; after: number[]; digest: string }
    assert.equal(row.digest, outputs[name])
    const sides = [row.before, row.after] as const
    for (const samples of sides) {
      assert.equal(samples.length, 24)
      assert(samples.every(ms => Number.isFinite(ms) && ms > 0))
    }
    const before = sides[left], after = sides[right]
    const ratio = median(after.map((ms, i) => ms / before[i]!))
    runs.push({ block, parentFixtureFirst: left === 0, parentLoadedFirst: (order === 'before') === (left === 0),
      before, after, ratio })
  }
}
console.log(JSON.stringify({ name, roots, node: process.version, digest: outputs[name],
  ratio: median(runs.map(run => run.ratio)), runs }))
