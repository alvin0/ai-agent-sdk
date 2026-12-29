import assert from 'node:assert/strict'
import { comparison, repeat } from './repeat.mjs'
import test from 'node:test'
import { settled, stats } from './steady.mjs'

test('three consecutive stable windows are required before reporting a warmed subject', () => {
  const values = (...medians) => medians.map(medianCpuMs => ({ medianCpuMs }))
  assert.equal(settled(values(1, 1)), false)
  assert.equal(settled(values(1, 1, 2)), false)
  assert.equal(settled(values(5, 1, 1.05, 1.01)), true)
  assert.equal(settled(values(0, 0, 0)), false)
})

test('per-operation samples determine CPU, throughput, latency and allocation totals', () => {
  const samples = Array.from({ length: 20 }, (_, i) => ({ cpuMs: 2, elapsedMs: i + 1, allocations: i }))
  const result = stats(samples)
  assert.equal(result.count, 20)
  assert.equal(result.cpuMs, 2)
  assert.equal(result.p50Ms, 10)
  assert.equal(result.p95Ms, 19)
  assert.equal(result.opsPerSecond, 1000 / 10.5)
  assert.equal(result.allocations, 9.5)
  assert.throws(() => stats([]))
  assert.throws(() => stats([{ cpuMs: 2, elapsedMs: null }]))
})

test('retries invalid measurements and shows per-run ratios and their median', async () => {
  const data = [9, 1, 1.6, 2, 9]
  const result = await repeat(3, async i => {
    const ratios = { cpu: { mean: data[i - 1] }, throughput: { mean: 1 } }
    const row = { name: 'simple', profiles: { steady: { ratios } }, memoryRatios: { peakRss: 1 } }
    return { status: i === 5 ? 2 : 0, report: { env: {}, valid: i !== 1, rows: [row] } }
  })
  assert.equal(result.status, 0)
  assert.deepEqual(result.comparisons[0].values, [1, 1.6, 2])
  assert.equal(result.comparisons[0].median, 1.6)
  assert.deepEqual(await repeat(2, async () => ({ status: 2 })), { status: 2 })
  assert.deepEqual(await repeat(2, async () => ({ status: 17 })), { status: 17 })
})


test('compares each subject with the baseline from its own run', () => {
  const report = (base, rust) => {
    const row = (subject, cost) => ({
      subject, name: 'one-tool', peakKiB: cost * 10,
      summary: { cpuMs: cost, p50Ms: cost, p95Ms: cost, opsPerSecond: 1000 / cost },
    })
    return { env: { subjects: ['0.1.19', 'rust'] }, valid: true,
      rows: [row('0.1.19', base), row('rust', rust)] }
  }
  const rows = comparison([report(4, 2), report(20, 5)])
  const cpu = rows.find(row => row.label === 'one-tool rust cpuMs')
  assert.deepEqual(cpu.values, [0.5, 0.25])
  assert.equal(cpu.median, 0.375)
  assert.equal(rows.find(row => row.label.endsWith('opsPerSecond')).median, 3)
  assert.throws(() => comparison([{ valid: false }]))
})
