import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { writeFileSync } from 'node:fs'
import { loadavg } from 'node:os'
import { agents } from './agents.mjs'
import { runtime } from './runtime.mjs'
import { countCrossings } from './crossings.mjs'
import { memoryProbe } from './memory.mjs'
import { activity, plan } from './metrics.mjs'
import { loadSdk, verifyBackend } from './sdk.mjs'

globalThis.fetch = () => assert.fail('Unexpected network request in offline benchmark')
const { name, backend, candidate, baseline, side, probe, block } = JSON.parse(process.argv[2])
const cold = name === 'cold-start'
const measureWasm = side === 'candidate' && backend === 'wasm'
const make = cold ? agents.simple : { ...agents, ...runtime }[name]

function timing(start, initialCpu, mockMs) {
  const elapsedMs = Number(process.hrtime.bigint() - start) / 1e6
  const { user, system } = process.cpuUsage(initialCpu)
  return { cpuMs: (user + system) / 1000, elapsedMs, mockMs }
}

async function timed(job) {
  const samples = []
  const start = activity()
  let reference
  for (let round = -plan.warmupPerBlock; round < plan.roundsPerBlock; round++) {
    if (job.clock) job.clock.mockMs = 0
    const cpu = process.cpuUsage()
    const time = process.hrtime.bigint()
    const output = await job.measure()
    const sample = timing(time, cpu, job.clock?.mockMs ?? 0)
    assert.notEqual(output, undefined, name)
    reference ??= output
    assert.deepEqual(output, reference, name + ' output drift on ' + side + ' round ' + round)
    job.check?.(output)
    samples.push({ block, side, round, load: loadavg()[0], ...sample })
  }
  return { output: reference, samples, start, end: activity() }
}

async function coldStart(sdk, start) {
  // The parent took this monotonic timestamp immediately before spawning Node.
  const launch = BigInt(process.argv[3])
  let sample
  const job = make(sdk, () => { sample = timing(launch, undefined, 0) })
  const output = await job.measure()
  assert(sample)
  return { output, start, end: activity(), samples: [{ block, side, round: 0, load: loadavg()[0], ...sample }] }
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
  const sdk = await loadSdk(side === 'baseline' ? baseline : candidate, name)
  memory?.imported()
  if (cold && probe === 'timing') return coldStart(sdk, start)
  return runFixture(sdk, memory, calls)
}

async function runFixture(sdk, memory, calls) {
  const job = await make(sdk)
  try {
    if (probe === 'timing') return await timed(job)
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
