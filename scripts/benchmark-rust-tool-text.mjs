import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { installRustRuntime, requireRustRuntime } from '../packages/core/src/internal/rust-runtime/index.ts'
import { utf16Units } from '../packages/core/src/primitives/utf16.ts'
import { truncateMiddleToTokens } from '../packages/core/src/agent/tool/output-budget/token-budget.ts'

const workloads = [
  { units: 128, budget: 8, samples: 15_000 },
  { units: 8_192, budget: 64, samples: 1_000 },
  { units: 262_144, budget: 512, samples: 30 },
]
const backends = ['typescript', 'native', 'wasm']
const operations = ['truncate', 'fingerprint']

function jsonTextFingerprint(text) {
  const runtime = requireRustRuntime()
  return runtime.toolArgumentFingerprintText?.(text) ?? runtime.toolArgumentFingerprint(utf16Units(text))
}

async function selectBackend(backend) {
  if (backend === 'typescript') return
  if (backend === 'native') await import('../packages/core/dist-node/runtime.js')
  else await import('../packages/core/dist-web/runtime.js')
  const runtime = await import('../packages/core/dist/internal/rust-runtime/index.js')
  assert.equal(runtime.rustRuntimeBackend(), backend)
  const binding = runtime.getRustRuntime()
  if (backend === 'native') {
    assert.equal(typeof binding.toolArgumentFingerprintText, 'function')
    assert.equal(typeof binding.toolTextWindowText, 'function')
  }
  installRustRuntime(backend, binding)
}

function exercise(operation, input, budget) {
  return operation === 'truncate'
    ? () => truncateMiddleToTokens(input, budget).text
    : () => jsonTextFingerprint(input)
}

function measure(action, samples) {
  let totalOutputUnits = 0
  const timed = []
  for (let sample = 0; sample < Math.min(300, samples); sample++) totalOutputUnits += action().length
  globalThis.gc()
  for (let trial = 0; trial < 3; trial++) {
    const start = performance.now()
    for (let sample = 0; sample < samples; sample++) totalOutputUnits += action().length
    timed.push((performance.now() - start) * 1_000 / samples)
  }
  const medianMicroseconds = timed.sort((left, right) => left - right)[1]
  const digest = createHash('sha256').update(action(), 'utf16le').digest('hex')
  return { medianMicroseconds, totalOutputUnits, digest, peakRssKiB: process.resourceUsage().maxRSS }
}

async function sample(operation, backend, workloadIndex) {
  await selectBackend(backend)
  const { units, budget, samples } = workloads[Number(workloadIndex)]
  const line = 'line: command=value🧪\ud800; completed\n'
  const input = line.repeat(Math.ceil(units / line.length)).slice(0, units)
  const result = measure(exercise(operation, input, budget), samples)
  console.log(JSON.stringify({ operation, backend, units, budget, samples, ...result }))
}

function runSample(operation, backend, workloadIndex) {
  const result = spawnSync(process.execPath, [
    '--expose-gc', '--experimental-strip-types', process.argv[1], '--sample', operation, backend, String(workloadIndex),
  ], { stdio: ['inherit', 'pipe', 'inherit'], encoding: 'utf8' })
  if (result.error !== undefined) throw result.error
  if (result.status !== 0) throw new Error(`${operation} ${backend} benchmark exited with ${result.status}`)
  return JSON.parse(result.stdout)
}

function runBenchmark() {
  console.log(JSON.stringify({ node: process.version, platform: process.platform, arch: process.arch }))
  for (const operation of operations) {
    for (const [index] of workloads.entries()) {
      const [reference, ...compiled] = backends.map(backend => runSample(operation, backend, index))
      for (const result of compiled) assert.equal(result.digest, reference.digest)
      for (const result of [reference, ...compiled]) console.log(JSON.stringify(result))
    }
  }
}

const [mode, operation, backend, workloadIndex] = process.argv.slice(2)
if (mode === '--sample') await sample(operation, backend, workloadIndex)
else runBenchmark()
