import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url))
const baseline = '50bf1500f0144602574e32d6882fc44b44488040'
const source = 'packages/core/src/agent/memory/token-estimator.ts'
const args = process.argv.slice(2)
const load = path => import(pathToFileURL(resolve(root, path)))
const workloads = [
  { name: 'ordinary', count: 64, mixed: true, loops: 2_000 },
  { name: 'large', count: 16_384, mixed: true, loops: 30 },
  { name: 'textOnly', count: 16_384, mixed: false, loops: 30 },
]

async function archived(directory) {
  const code = execFileSync('git', ['show', `${baseline}:${source}`], { cwd: root, encoding: 'utf8' })
  const path = join(directory, 'token-estimator.ts')
  writeFileSync(path, code)
  return (await load(path)).estimateContextTokens
}

async function activate(backend, glue, binary) {
  const { installRustRuntime, rustRuntimeBackend } = await load('packages/core/src/internal/rust-runtime/index.ts')
  assert(glue, 'Native addon or WASM glue path required')
  if (backend === 'native') {
    installRustRuntime('native', createRequire(import.meta.url)(resolve(root, glue)))
  } else {
    assert(backend === 'wasm' && binary, 'Pass wasm, glue and binary paths')
    const binding = await load(glue)
    await binding.default({ module_or_path: readFileSync(resolve(root, binary)) })
    installRustRuntime('wasm', binding)
  }
  assert.equal(rustRuntimeBackend(), backend)
}

function fixture(History, count, mixed) {
  const history = new History({ maxEntries: count })
  const text = { type: 'text', text: ('Read λ 😀 before the next step. ').repeat(12) }
  const image = { type: 'image', detail: 'high', source: { kind: 'url', url: 'https://example.test/image' } }
  const document = { type: 'document', pages: 12, source: { kind: 'file', fileId: 'pdf-fixture' } }
  const nested = {
    type: 'tool-result', toolCallId: 'offline', content: [text, image, document],
  }
  const entries = Array.from({ length: count }, (_, index) => ({
    event: { kind: 'user', message: {
      id: `context-${index}`, role: 'user', source: { kind: 'user' },
      content: mixed && index % 3 === 0 ? [text, document, nested] : [text],
    } },
  }))
  if (typeof history.appendBatch === 'function') history.appendBatch(entries)
  else for (const { event } of entries) history.append(event)
  return {
    system: 'Continue the original request.',
    messages: history.messages(),
    tools: [{ name: 'fixture', description: 'Lookup', parameters: { type: 'object' } }],
  }
}

function sample(estimate, input, loops, expected) {
  globalThis.gc()
  const start = performance.now()
  let value
  for (let index = 0; index < loops; index++) value = estimate(input)
  const elapsed = performance.now() - start
  assert.equal(value, expected)
  return elapsed
}

function median(values) {
  const ordered = values.toSorted((a, b) => a - b)
  return (ordered[Math.floor((ordered.length - 1) / 2)] + ordered[Math.floor(ordered.length / 2)]) / 2
}

function compare(before, after, input, loops) {
  const expected = before(input)
  assert.equal(after(input), expected)
  sample(before, input, loops, expected)
  sample(after, input, loops, expected)
  const baselineSamples = []
  const samples = []
  for (let iteration = 0; iteration < 5; iteration++) {
    if (iteration % 2 === 0) {
      baselineSamples.push(sample(before, input, loops, expected))
      samples.push(sample(after, input, loops, expected))
    } else {
      samples.push(sample(after, input, loops, expected))
      baselineSamples.push(sample(before, input, loops, expected))
    }
  }
  return {
    count: input.messages.length, tokens: expected, loops, samples, baselineSamples,
    median: median(samples), baselineMedian: median(baselineSamples),
    pairedRatio: median(samples.map((value, index) => value / baselineSamples[index])),
  }
}

async function packedSample(backend, directory) {
  const manifest = JSON.parse(readFileSync(join(directory, 'package.json'), 'utf8'))
  assert.equal(manifest.name, '@alvin0/ai-agent-sdk-core')
  const conditions = { typescript: 'import', native: 'node', wasm: 'worker' }
  const loadEntry = name => load(join(directory, manifest.exports[name][conditions[backend]]))
  const { estimateContextTokens } = await loadEntry('./memory')
  const { History } = await loadEntry('./agent')
  const marker = join(directory, 'dist/internal/rust-runtime/index.js')
  const detected = existsSync(marker) ? (await load(marker)).rustRuntimeBackend() : undefined
  assert.equal(detected ?? 'typescript', backend)

  const results = {}
  for (const { name, count, mixed, loops } of workloads) {
    const input = fixture(History, count, mixed)
    const tokens = estimateContextTokens(input)
    for (let warm = 0; warm < 2; warm++) sample(estimateContextTokens, input, loops, tokens)
    const samples = Array.from({ length: 5 }, () => sample(estimateContextTokens, input, loops, tokens))
    results[name] = { count: input.messages.length, tokens, loops, samples, median: median(samples) }
  }
  console.log(JSON.stringify({ backend, version: manifest.version, results }))
}

function packedResults(lanes) {
  return Object.fromEntries(workloads.map(({ name }) => {
    const { count, tokens, loops } = lanes.original[0].results[name]
    const prior = lanes.previous.map(run => run.results[name].median)
    const results = Object.fromEntries(Object.entries(lanes).map(([label, runs]) => {
      const samples = runs.map(({ results }) => {
        const result = results[name]
        assert.deepEqual([result.count, result.tokens, result.loops], [count, tokens, loops])
        return result.median
      })
      return [label, { samples, median: median(samples), pairedRatio: median(samples.map((x, i) => x / prior[i])) }]
    }))
    return [name, { count, tokens, loops, ...results }]
  }))
}

function comparePacked(backend, paths) {
  assert(backend === 'native' || backend === 'wasm', 'Pass native or wasm after --packed')
  const [original, previous, control, candidate] = paths
  const directories = { original, previous, control, candidate }
  const roles = Object.keys(directories)
  assert(roles.every(role => directories[role]), 'Pass original, previous, control and candidate Core install paths')
  const lanes = Object.fromEntries(roles.map(role => [role, []]))
  for (let round = 0; round < roles.length; round++) {
    for (let slot = 0; slot < roles.length; slot++) {
      const role = roles[(round + slot) % roles.length]
      const expected = role === 'original' ? 'typescript' : backend
      const output = execFileSync(process.execPath, [
        '--expose-gc', fileURLToPath(import.meta.url), '--packed-sample', expected, resolve(directories[role]),
      ], { encoding: 'utf8' })
      lanes[role].push(JSON.parse(output))
    }
  }
  const versions = Object.fromEntries(roles.map(role => [role, lanes[role][0].version]))
  console.log(JSON.stringify({
    backend, node: process.version, rounds: roles.length, units: 'ms per sample', versions,
    results: packedResults(lanes), processes: lanes,
  }))
}

async function main(backend, glue, binary) {
  assert(globalThis.gc, 'Run with --expose-gc')
  const directory = mkdtempSync(join(tmpdir(), 'sdk-context-token-cost-'))
  try {
    const before = await archived(directory)
    await activate(backend, glue, binary)
    const { estimateContextTokens } = await load(source)
    const { History } = await load('packages/core/src/agent/history/history.ts')
    const results = Object.fromEntries(workloads.map(({ name, count, mixed, loops }) =>
      [name, compare(before, estimateContextTokens, fixture(History, count, mixed), loops)]))
    console.log(JSON.stringify({ backend, baseline, node: process.version, results }))
  } finally {
    rmSync(directory, { recursive: true, force: true })
  }
}

if (args[0] === '--packed') comparePacked(args[1], args.slice(2))
else if (args[0] === '--packed-sample') await packedSample(...args.slice(1))
else await main(...args)
