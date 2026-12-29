import assert from 'node:assert/strict'
import { cpus, loadavg } from 'node:os'
import targets from './targets.json' with { type: 'json' }

export const plan = {
  blocks: 4, warmupPerBlock: 40, roundsPerBlock: 25, coldProcesses: 16,
  wasmAgents100GapSeconds: 5,
  minWarmupMs: { young: 0, steady: 3000 },
  probeWarmup: 3, memoryRuns: 5, crossingRuns: 1,
}
export const quiet = { maxLoad1: 2, maxOtherCores: 0.5 }

export function schedule(cold) {
  const blocks = cold ? plan.coldProcesses : plan.blocks
  return Array.from({ length: blocks }, (_, block) => {
    const order = block % 2 === 0 ? ['baseline', 'candidate'] : ['candidate', 'baseline']
    return order.map(side => ({ block, side }))
  }).flat()
}

export function activity() {
  const usage = process.cpuUsage()
  const processMs = (usage.user + usage.system) / 1000
  const busyMs = cpus().reduce((sum, { times }) => sum + times.user + times.nice + times.sys + times.irq, 0)
  return { elapsedMs: performance.now(), processMs, busyMs, load: loadavg() }
}

export function validity(before, after, rows) {
  const loads = [before[0], after[0]]
  let elapsed = 0
  let otherMs = 0
  for (const { blocks, samples } of rows) {
    for (const { start, end, warmup, gapLoads = [] } of blocks) {
      if (warmup) loads.push(warmup.maxLoad1)
      loads.push(start.load[0], end.load[0], ...gapLoads)
      elapsed += end.elapsedMs - start.elapsedMs
      otherMs += end.busyMs - start.busyMs - (end.processMs - start.processMs)
    }
    loads.push(...samples.map(sample => sample.load))
  }
  const maxLoad1 = Math.max(...loads)
  const otherCores = Math.max(0, otherMs / elapsed)
  const valid = process.platform !== 'win32' && maxLoad1 <= quiet.maxLoad1 && otherCores <= quiet.maxOtherCores
  return { valid, maxLoad1, otherCores, quiet }
}

export function allocations(trace, count) {
  // Each collection reports V8 allocations since its predecessor.
  const events = trace.split('\n').filter(line => line.includes(' gc='))
  const values = events.map(line => {
    const raw = /\sallocated=(\d+)\b/.exec(line)?.[1]
    assert(raw, 'Missing V8 allocation counter')
    // V8 prints a size_t delta. Back-to-back collections can report a small
    // negative change in object size as an unsigned 64-bit value.
    return Number(BigInt.asIntN(64, BigInt(raw)))
  })
  assert(values.length > 0 && values.every(Number.isSafeInteger), 'V8 did not report usable allocations')
  const v8AllocatedBytes = values.reduce((a, b) => a + b, 0) / count
  assert(v8AllocatedBytes > 0)
  return { v8AllocatedBytes, gcIntervalsBytes: values }
}

function distribution(samples, key) {
  const sorted = samples.map(sample => sample[key]).sort((a, b) => a - b)
  const percentile = p => sorted[Math.ceil(sorted.length * p / 100) - 1]
  const average = values => values.reduce((a, b) => a + b, 0) / values.length
  const groups = Map.groupBy(samples, sample => sample.block)
  const blockMeans = Array.from(groups.values(), block => average(block.map(sample => sample[key])))
  return {
    mean: average(sorted), p50: percentile(50), p95: percentile(95), p99: percentile(99),
    blockMeans, minMean: Math.min(...blockMeans), maxMean: Math.max(...blockMeans),
  }
}

export function summary(samples, side, blocks) {
  const measured = samples.filter(sample => sample.round >= 0 && sample.side === side)
  const elapsedMs = distribution(measured, 'elapsedMs')
  const mockMs = distribution(measured, 'mockMs')
  const cpuMs = distribution(measured, 'cpuMs')
  const stats = { elapsedMs, mockMs, cpuMs, opsPerSecond: 1000 / elapsedMs.mean }
  const snapshots = blocks.filter(b => b.side === side).map(b => ({ block: b.block, ...b.finished }))
  if (snapshots[0]?.anonBytes !== undefined) {
    stats.anonBytes = distribution(snapshots, 'anonBytes')
    stats.fileBytes = distribution(snapshots, 'fileBytes')
  }
  return stats
}

function ratio(numerator, denominator) {
  assert.equal(numerator.blockMeans.length, denominator.blockMeans.length)
  const blocks = numerator.blockMeans.map((value, i) => value / denominator.blockMeans[i])
  return { mean: numerator.mean / denominator.mean, blocks, min: Math.min(...blocks), max: Math.max(...blocks) }
}

export function compare(name, backend, baseline, candidate) {
  const ratios = {
    cpu: ratio(candidate.cpuMs, baseline.cpuMs),
    throughput: ratio(baseline.elapsedMs, candidate.elapsedMs),
  }
  if (candidate.anonBytes) ratios.anon = ratio(candidate.anonBytes, baseline.anonBytes)
  const proposed = {}
  if (backend === targets.backend) {
    const cpu = targets.maxCpuRatio.groups.find(group => group.workloads.includes(name))
    const rate = targets.minThroughputRatio.groups.find(group => group.workloads.includes(name))
    if (cpu) proposed.cpu = { source: cpu.source, met: ratios.cpu.mean <= targets.maxCpuRatio.limit }
    if (rate) {
      proposed.throughput = { source: rate.source, met: ratios.throughput.mean >= targets.minThroughputRatio.limit }
    }
  }
  return { ratios, proposed }
}

export function compareMemory(backend, { baseline, candidate }) {
  const v8Allocated = candidate.v8AllocatedBytes / baseline.v8AllocatedBytes
  const peakRss = candidate.peakRssBytes / baseline.peakRssBytes
  const { source, limit } = targets.maxMemoryRatio
  const proposed = backend === targets.backend ? { peakRss: { source, met: peakRss <= limit } } : {}
  return { v8Allocated, peakRss, proposed }
}
