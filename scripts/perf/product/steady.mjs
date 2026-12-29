import assert from 'node:assert/strict'
import { setImmediate as tick } from 'node:timers/promises'
import { activity } from './metrics.mjs'

export function settings(short) {
  return {
    short, minMs: short ? 150 : 3000, windowMs: short ? 40 : 250,
    maxMs: short ? 2000 : 30000, rounds: short ? 25 : 100, minWindowOperations: 8,
    rule: 'Three consecutive positive median CPU times per operation, largest at most 1.10 times the smallest.',
  }
}

export function settled(windows) {
  if (windows.length < 3) return false
  const recent = windows.slice(-3).map(window => window.medianCpuMs)
  return Math.min(...recent) > 0 && Math.max(...recent) <= 1.10 * Math.min(...recent)
}

function percentile(sorted, percent) {
  return sorted[Math.ceil(sorted.length * percent / 100) - 1]
}

export function stats(samples) {
  assert(samples.length)
  const average = field => {
    const values = samples.map(row => row[field])
    assert(values.every(value => Number.isFinite(value) && value >= 0))
    return values.reduce((a, b) => a + b) / samples.length
  }
  const elapsedMs = average('elapsedMs')
  assert(elapsedMs > 0)
  const elapsed = samples.map(row => row.elapsedMs).sort((a, b) => a - b)
  const result = { count: samples.length, cpuMs: average('cpuMs'), elapsedMs,
    p50Ms: percentile(elapsed, 50), p95Ms: percentile(elapsed, 95), opsPerSecond: 1000 / elapsedMs }
  for (const field of ['allocations', 'reallocations', 'bytesAllocated', 'mockMs']) {
    if (field in samples[0]) result[field] = average(field)
  }
  return result
}

async function warm(run, plan) {
  const begin = performance.now()
  let elapsedMs = 0, operations = 0, maxLoad1 = 0
  const windows = []
  do {
    const values = []
    const start = performance.now()
    do {
      const sample = await run(-1 - operations++)
      maxLoad1 = Math.max(sample.load, maxLoad1)
      values.push(sample.cpuMs)
      if (operations % 128 === 0) await tick()
    } while (values.length < plan.minWindowOperations || performance.now() - start < plan.windowMs)
    values.sort((a, b) => a - b)
    windows.push({ operations: values.length, medianCpuMs: percentile(values, 50) })
    elapsedMs = performance.now() - begin
  } while (elapsedMs < plan.maxMs && (elapsedMs < plan.minMs || !settled(windows)))
  return { operations, windows, maxLoad1, elapsedMs, stable: elapsedMs >= plan.minMs && settled(windows) }
}

export async function steady(run, plan) {
  const start = activity()
  const warmup = await warm(run, plan)
  const samples = []
  for (let i = 0; i < plan.rounds; i++) samples.push(await run(i))
  const peakKiB = process.resourceUsage().maxRSS
  return { warmup, samples, start, end: activity(), peakKiB }
}
