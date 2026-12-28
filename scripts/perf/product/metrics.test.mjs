import assert from 'node:assert/strict'
import { test } from 'node:test'
import { allocations, compare, plan, quiet, schedule, summary, validity } from './metrics.mjs'

test('each pair of isolated processes reverses the previous order', () => {
  const order = schedule(false)
  assert.equal(order.length, 2 * plan.blocks)
  assert(plan.blocks >= 3)
  assert.deepEqual(order.slice(0, 4), [
    { block: 0, side: 'baseline' }, { block: 0, side: 'candidate' },
    { block: 1, side: 'candidate' }, { block: 1, side: 'baseline' },
  ])
  assert(schedule(true).length >= 30)
})

test('V8 intervals include reclaimed bytes and handle a shrinking heap', () => {
  const trace = [100, '18446744073709545504', 6412].map(bytes => 'pause=1 gc=mc allocated=' + bytes).join('\n')
  assert.deepEqual(allocations(trace, 2), { v8AllocatedBytes: 200, gcIntervalsBytes: [100, -6112, 6412] })
  assert.throws(() => allocations(trace + '\npause=1 gc=s', 2))
  assert.throws(() => allocations('', 1))
})

test('percentiles pool individual operations, excluding both warm-up and the other side', () => {
  const samples = Array.from({ length: 100 }, (_, i) => ({
    block: Math.floor(i / 25), round: i % 25, side: 'baseline', cpuMs: 2, elapsedMs: i + 1, mockMs: 0.5,
  }))
  samples.push({ ...samples[0], round: -1, elapsedMs: 1000 }, { ...samples[0], side: 'candidate', elapsedMs: 1000 })
  const stats = summary(samples, 'baseline', {})
  assert.deepEqual(stats.elapsedMs, {
    mean: 50.5, p50: 50, p95: 95, p99: 99, blockMeans: [13, 38, 63, 88], minMean: 13, maxMean: 88,
  })
  assert.equal(stats.opsPerSecond, 1000 / 50.5)
  assert.equal(stats.cpuMs.mean, 2)
  assert.equal(stats.mockMs.mean, 0.5)
})

test('a busy interval invalidates a run even if both endpoints are quiet', () => {
  const start = { load: [0], elapsedMs: 0, busyMs: 0, processMs: 0 }
  const end = { load: [1], elapsedMs: 1000, busyMs: 1100, processMs: 1000 }
  const check = (load, finish) => validity([0], [1], [{ blocks: [{ start, end: finish }], samples: [{ load }] }])
  assert.equal(check(1, end).valid, process.platform !== 'win32')
  assert.equal(check(quiet.maxLoad1 + 1, end).valid, false)
  assert.equal(check(1, { ...end, busyMs: 2000 }).valid, false)
})

test('native targets report provenance and peak RSS independently of V8 allocations', () => {
  const stats = { cpuMs: { mean: 1 }, opsPerSecond: 1, v8AllocatedBytes: 10, peakRssBytes: 1 }
  const next = { ...stats, v8AllocatedBytes: 1, peakRssBytes: 2 }
  const goal = name => compare(name, 'native', stats, next).proposed
  assert.deepEqual(goal('steps-3x4').throughput, { source: 'maintainer', met: false })
  assert.deepEqual(goal('simple').cpu, { source: 'maintainer', met: true })
  assert.equal(goal('start-runtime').cpu.source, 'proposed')
  assert.equal(goal('session-3x4').throughput.source, 'proposed')
  assert.equal(goal('simple').peakRss.met, false)
  assert.deepEqual(compare('simple', 'wasm', stats, stats).proposed, {})
})
