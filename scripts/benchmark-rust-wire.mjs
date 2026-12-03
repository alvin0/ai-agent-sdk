import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { performance } from 'node:perf_hooks'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { request, workloads } from './fixtures/benchmark-wire.mjs'

const backends = ['typescript', 'native', 'wasm']
const runner = fileURLToPath(import.meta.url)

function packageRoot(consumer, slug) {
  return resolve(consumer, 'node_modules', '@alvin0', `ai-agent-sdk-${slug}`)
}

function importFile(root, entry) {
  return import(pathToFileURL(resolve(root, entry)))
}

async function importPackage(root, backend) {
  const manifest = JSON.parse(readFileSync(resolve(root, 'package.json'), 'utf8'))
  const entry = manifest.exports['.']
  const condition = { typescript: 'import', native: 'node', wasm: 'browser' }[backend]
  return importFile(root, entry[condition])
}

function orderedFields(value) {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return value
  return Object.fromEntries(Object.keys(value).sort().map(key => [key, value[key]]))
}

function digest(value) {
  const json = JSON.stringify(value, (_key, part) => orderedFields(part))
  return createHash('sha256').update(json).digest('hex')
}

async function* input(frames) {
  yield* frames
}

async function translate(config) {
  const chunks = []
  for await (const chunk of config.protocol.translate(input(config.frames), request, 'Benchmark')) chunks.push(chunk)
  return chunks
}

function assertChunks(chunks) {
  assert(chunks.some(chunk => chunk.type === 'text-delta' && chunk.text === 'Looking up Hanoi.'))
  const blocks = chunks.filter(chunk => chunk.type === 'block-end').map(chunk => chunk.block)
  assert(blocks.some(block => block.type === 'reasoning' && block.text === 'Check the record.'))
  assert(blocks.some(block => block.type === 'tool-call' && block.arguments === '{"city":"Hanoi"}'))
  assert(chunks.some(chunk => chunk.type === 'usage' && chunk.usage.totalTokens === 13))
  assert(chunks.some(chunk => chunk.type === 'finish'))
}

async function probeStream(config) {
  if (config.binding === undefined) return translate(config)
  const [name, method] = config.probe
  const prototype = config.binding[name].prototype
  const descriptor = Object.getOwnPropertyDescriptor(prototype, method)
  assert.equal(typeof descriptor?.value, 'function', `Missing Rust method ${name}.${method}`)
  let calls = 0
  Object.defineProperty(prototype, method, { ...descriptor, value(...args) {
    calls++
    return Reflect.apply(descriptor.value, this, args)
  } })
  try {
    const chunks = await translate(config)
    assert(calls > 0, `Protocol did not call ${name}.${method}`)
    return chunks
  } finally {
    Object.defineProperty(prototype, method, descriptor)
  }
}

function serialize(protocol) {
  return protocol.serialize(request, protocol.defaultDialect)
}

function measureRequest(protocol, iterations, expectedLength) {
  let bytes = 0
  const start = performance.now()
  for (let index = 0; index < iterations; index++) bytes += JSON.stringify(serialize(protocol)).length
  const elapsed = performance.now() - start
  assert.equal(bytes, expectedLength * iterations)
  return elapsed * 1000 / iterations
}

async function measureStream(config, iterations, expectedLength) {
  let chunks = 0
  const start = performance.now()
  for (let index = 0; index < iterations; index++) chunks += (await translate(config)).length
  const elapsed = performance.now() - start
  assert.equal(chunks, expectedLength * iterations)
  return elapsed * 1000 / iterations
}

async function benchmark(config, iterations) {
  const serialized = serialize(config.protocol)
  assert.equal(serialized.model, request.options.model)
  const length = JSON.stringify(serialized).length
  const chunks = await probeStream(config)
  assertChunks(chunks)
  measureRequest(config.protocol, 100, length)
  await measureStream(config, 100, chunks.length)
  const requestMicroseconds = measureRequest(config.protocol, iterations, length)
  const streamMicroseconds = await measureStream(config, iterations, chunks.length)
  assert.equal(digest(serialize(config.protocol)), digest(serialized))
  assert.equal(digest(await translate(config)), digest(chunks))
  return { requestMicroseconds, streamMicroseconds, frames: config.frames.length, chunks: chunks.length,
    evidence: { request: digest(serialized), stream: digest(chunks) } }
}

async function loadBackend(consumer, backend) {
  const core = packageRoot(consumer, 'core')
  await importPackage(core, backend)
  if (backend !== 'typescript') {
    const marker = await importFile(core, './dist/internal/rust-runtime/index.js')
    assert.equal(marker.rustRuntimeBackend(), backend, 'Unexpected packed core backend')
  }
}

async function loadProtocol(config) {
  const { consumer, backend, workload } = config
  const root = packageRoot(consumer, workload.path)
  const module = await importPackage(root, backend)
  let binding
  if (backend !== 'typescript') {
    const marker = await importFile(root, './dist/internal/rust-runtime/index.js')
    assert.equal(marker.rustRuntimeBackend(), backend, `Unexpected ${workload.path} backend`)
    binding = marker.getWireRuntime()
    assert(binding, `Missing ${workload.path} Rust binding`)
  }
  return { ...workload, protocol: module[workload.exportName], binding }
}

async function child(consumer, backend, iterations) {
  await loadBackend(consumer, backend)
  const result = {}
  for (const workload of workloads) {
    const config = await loadProtocol({ consumer, backend, workload })
    result[workload.path] = await benchmark(config, iterations)
  }
  return result
}

function runChild(consumer, backend, iterations) {
  const flags = backend === 'wasm' ? ['--conditions=browser'] : []
  const result = spawnSync(process.execPath, [...flags, runner, '--child', consumer, backend, iterations], {
    encoding: 'utf8',
  })
  if (result.status !== 0) throw new Error(`Benchmark failed for ${backend}\n${result.stderr}`, { cause: result.error })
  return JSON.parse(result.stdout)
}

function positiveInteger(value, fallback) {
  const number = value === undefined ? fallback : Number(value)
  assert(Number.isSafeInteger(number) && number > 0, 'Expected a positive integer')
  return number
}

function median(values) {
  return values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)]
}

function summarize(samples, path) {
  const grouped = Object.fromEntries(backends.map(backend => [backend, samples[backend].map(sample => sample[path])]))
  const reference = grouped.typescript[0]
  for (const sample of Object.values(grouped).flat()) {
    assert.deepEqual(sample.evidence, reference.evidence, `Observable wire output changed in ${path}`)
    assert.equal(sample.chunks, reference.chunks)
  }
  return { frames: reference.frames, chunks: reference.chunks, evidence: reference.evidence,
    ...Object.fromEntries(backends.map(backend => [backend, {
      requestMicroseconds: median(grouped[backend].map(sample => sample.requestMicroseconds)),
      streamMicroseconds: median(grouped[backend].map(sample => sample.streamMicroseconds)),
    }])) }
}

function run(archived, candidate, options) {
  const samples = Object.fromEntries(backends.map(backend => [backend, []]))
  for (let round = 0; round < options.rounds; round++) {
    for (let offset = 0; offset < backends.length; offset++) {
      const backend = backends[(round + offset) % backends.length]
      const consumer = backend === 'typescript' ? archived : candidate
      samples[backend].push(runChild(resolve(consumer), backend, options.iterations))
    }
  }
  return Object.fromEntries(workloads.map(({ path }) => [path, summarize(samples, path)]))
}

const [first, second, iterationsInput, roundsInput] = process.argv.slice(2)
if (first === '--child') {
  console.log(JSON.stringify(await child(second, iterationsInput, positiveInteger(roundsInput, 1000))))
} else {
  assert(first && second,
    'Usage: node scripts/benchmark-rust-wire.mjs BASELINE_CONSUMER CANDIDATE_CONSUMER [N] [ROUNDS]')
  const iterations = positiveInteger(iterationsInput, 1000)
  const rounds = positiveInteger(roundsInput, 5)
  console.log(JSON.stringify({ node: process.version, platform: process.platform, arch: process.arch,
    iterations, rounds, results: run(first, second, { iterations, rounds }) }, null, 2))
}
