import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { writeFileSync } from 'node:fs'
import { loadavg } from 'node:os'
import { setImmediate as tick } from 'node:timers/promises'
import { agents, team } from './agents.mjs'
import { steady } from './steady.mjs'
import { runtime } from './runtime.mjs'
import { countCrossings } from './crossings.mjs'
import { memoryProbe, resident } from './memory.mjs'
import { activity, plan } from './metrics.mjs'
import { loadSdk, verifyBackend } from './sdk.mjs'

globalThis.fetch = () => assert.fail('Unexpected network request in offline benchmark')
const { name, backend, candidate, baseline, side, probe, block, profile, steadyPlan } = JSON.parse(process.argv[2])
const cold = name === 'cold-start'
const directory = side === 'baseline' ? baseline : candidate
const measureWasm = side === 'candidate' && backend === 'wasm'
const make = cold ? agents.simple
  : { ...agents, ...runtime, 'team-2': sdk => team(sdk, ['alpha', 'beta']) }[name]

function timing(start, initialCpu, mockMs) {
  const elapsedMs = Number(process.hrtime.bigint() - start) / 1e6
  const { user, system } = process.cpuUsage(initialCpu)
  return { cpuMs: (user + system) / 1000, elapsedMs, mockMs }
}

async function timed(job) {
  const samples = []
  const start = activity()
  let reference
  async function runRound(round) {
    if (job.clock) job.clock.mockMs = 0
    const cpu = process.cpuUsage()
    const time = process.hrtime.bigint()
    const output = await job.measure()
    const sample = timing(time, cpu, job.clock?.mockMs ?? 0)
    assert.notEqual(output, undefined, name)
    reference ??= output
    assert.deepEqual(output, reference, name + ' output drift on ' + side + ' round ' + round)
    job.check?.(output)
    return { block, side, round, load: loadavg()[0], ...sample }
  }

  if (probe === 'steady') {
    const record = await steady(runRound, steadyPlan)
    return { ...record, output: reference }
  }
  const warmup = await warm(runRound, samples)
  for (let i = 0; i < plan.roundsPerBlock; i++) samples.push(await runRound(i))
  return { output: reference, samples, warmup, start, end: activity(), finished: resident() }
}

async function warm(runRound, samples) {
  const start = performance.now()
  let maxLoad1 = 0
  let operations = 0
  while (operations < plan.warmupPerBlock || performance.now() - start < plan.minWarmupMs[profile]) {
    const sample = await runRound(-1 - operations)
    // Avoid retaining thousands of warm-up records on fast operations.
    if (operations < plan.warmupPerBlock) samples.push(sample)
    maxLoad1 = Math.max(maxLoad1, sample.load)
    operations++
    // Give finalizers a turn even in fixtures consisting entirely of microtasks.
    if (operations % 128 === 0) await tick()
  }
  return { operations, elapsedMs: performance.now() - start, maxLoad1 }
}

async function coldStart(sdk, start) {
  // The parent took this monotonic timestamp immediately before spawning Node.
  const launch = BigInt(process.argv[3])
  let sample
  const job = make(sdk, () => { sample = timing(launch, undefined, 0) })
  const output = await job.measure()
  assert(sample)
  const samples = [{ block, side, round: 0, load: loadavg()[0], ...sample }]
  return { output, start, end: activity(), finished: resident(), samples }
}

async function diagnostic(job, memory, calls) {
  if (!cold) {
    for (let i = 0; i < plan.probeWarmup; i++) await job.measure()
    memory?.begin()
  }
  const before = cold ? { toJs: 0, toRust: 0, glue: 0 } : { ...calls }
  const warmRuns = memory ? plan.memoryRuns : plan.crossingRuns
  const runs = cold ? 1 : warmRuns
  let output
  for (let i = 0; i < runs; i++) output = await job.measure()
  if (memory) return { output, ...memory.finish() }
  const toJs = calls.toJs - before.toJs
  const toRust = calls.toRust - before.toRust
  const glue = calls.glue - before.glue
  assert(toJs + toRust > 0, 'No WASM calls counted for ' + name)
  return { output, toJs, toRust, toRustWithoutGlue: toRust - glue }
}

async function run() {
  const calls = probe === 'crossings' ? countCrossings() : undefined
  const memory = probe === 'memory' ? memoryProbe(measureWasm) : undefined
  const start = cold ? activity() : undefined
  if (cold) memory?.begin()
  const sdk = await loadSdk(directory, name)
  memory?.imported()
  if (cold && probe === 'timing') return coldStart(sdk, start)
  const imported = probe === 'timing' ? resident() : undefined
  return { imported, ...await runFixture(sdk, memory, calls) }
}

async function runFixture(sdk, memory, calls) {
  const job = await make(sdk)
  try {
    if (probe === 'timing' || probe === 'steady') return await timed(job)
    const result = await diagnostic(job, memory, calls)
    job.check?.(result.output)
    return result
  } finally {
    await job.close?.()
  }
}

const { output, ...result } = await run()
if (side === 'candidate') await verifyBackend(candidate, backend, name)
const { canonicalJson } = await import('../p1-agent-ab.mts')
const outputSha256 = createHash('sha256').update(canonicalJson(output)).digest('hex')
writeFileSync(3, JSON.stringify({ ...result, outputSha256 }))
