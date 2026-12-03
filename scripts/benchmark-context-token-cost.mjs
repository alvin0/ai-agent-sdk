import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url))
const baseline = '50bf1500f0144602574e32d6882fc44b44488040'
const source = 'packages/core/src/agent/memory/token-estimator.ts'
const [backend, glue, binary] = process.argv.slice(2)
const load = path => import(pathToFileURL(resolve(root, path)))

async function archived(directory) {
  const code = execFileSync('git', ['show', `${baseline}:${source}`], { cwd: root, encoding: 'utf8' })
  const path = join(directory, 'token-estimator.ts')
  writeFileSync(path, code)
  return (await load(path)).estimateContextTokens
}

async function activate() {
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
  history.appendBatch(entries)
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
  const median = values => values.toSorted((a, b) => a - b)[2]
  return {
    count: input.messages.length, tokens: expected, loops, samples, baselineSamples,
    median: median(samples), baselineMedian: median(baselineSamples),
    pairedRatio: median(samples.map((value, index) => value / baselineSamples[index])),
  }
}

async function main() {
  assert(globalThis.gc, 'Run with --expose-gc')
  const directory = mkdtempSync(join(tmpdir(), 'sdk-context-token-cost-'))
  try {
    const before = await archived(directory)
    await activate()
    const { estimateContextTokens } = await load(source)
    const { History } = await load('packages/core/src/agent/history/history.ts')
    const results = {
      ordinary: compare(before, estimateContextTokens, fixture(History, 64, true), 2_000),
      large: compare(before, estimateContextTokens, fixture(History, 16_384, true), 30),
      textOnly: compare(before, estimateContextTokens, fixture(History, 16_384, false), 30),
    }
    console.log(JSON.stringify({ backend, baseline, node: process.version, results }))
  } finally {
    rmSync(directory, { recursive: true, force: true })
  }
}

await main()
