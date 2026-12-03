import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const workspace = fileURLToPath(new URL('..', import.meta.url))
const baseline = '50bf1500f0144602574e32d6882fc44b44488040'
const source = 'packages/core/src/composition/embedding/planner.ts'
const [backend, glue, binary] = process.argv.slice(2)
const importFile = path => import(pathToFileURL(resolve(workspace, path)))

async function loadOriginal(directory) {
  const code = execFileSync('git', ['show', `${baseline}:${source}`], { cwd: workspace, encoding: 'utf8' })
  const rewritten = code.replace(/from '([.][^']+)'/g, (_, ref) =>
    `from '${pathToFileURL(resolve(workspace, dirname(source), ref)).href}'`)
  const target = join(directory, 'planner.ts')
  writeFileSync(target, rewritten)
  return importFile(target)
}

async function loadCurrent() {
  const { installRustRuntime, rustRuntimeBackend } = await importFile(
    'packages/core/src/internal/rust-runtime/index.ts',
  )
  if (backend === 'native') {
    assert(glue, 'Native addon path required')
    installRustRuntime('native', createRequire(import.meta.url)(resolve(workspace, glue)))
  } else if (backend === 'wasm') {
    assert(glue && binary, 'WASM glue and binary paths required')
    const binding = await importFile(glue)
    await binding.default({ module_or_path: readFileSync(resolve(workspace, binary)) })
    installRustRuntime('wasm', binding)
  } else {
    assert.equal(backend, 'compatibility')
  }
  assert.equal(rustRuntimeBackend() ?? 'compatibility', backend)
  return importFile(source)
}

function workload(items, repeats, text, custom) {
  return { items, repeats, text, custom }
}

function execute(plan, estimateTokens, workload) {
  let corpus = 0
  let measured = 0
  let digest = 0
  let batches = 0
  const resolveCost = workload.custom ? text => {
    measured++
    return (text.length % 43) + 1
  } : estimateTokens
  for (let iteration = 0; iteration < workload.repeats; iteration++) {
    const { hash, seen, batchCount } = partition(plan, resolveCost, workload)
    digest = Math.imul(digest, 31) ^ hash
    corpus += seen
    batches += batchCount
  }
  assert.equal(corpus, workload.items * workload.repeats)
  assert.equal(measured, workload.custom ? corpus : 0)
  return { digest, corpus, batches, measured }
}

function partition(plan, estimateTokens, workload) {
  let pulled = 0
  let seen = 0
  let hash = 0
  let batchCount = 0
  function* corpus() {
    for (let index = 0; index < workload.items; index++) {
      pulled++
      yield { index, contentParts: [{ type: 'text', text: workload.text }, { type: 'text', text: String(index) }] }
    }
  }
  const limits = { maxItems: 32, maxTokens: 5_000, maxBytes: 21_000, estimateTokens }
  for (const batch of plan(corpus(), limits)) {
    assert.equal(batch.batchIndex, batchCount++)
    for (const item of batch.items) assert.equal(item.index, seen++)
    assert(pulled - seen <= 1)
    hash = Math.imul(hash, 31) ^ batch.bytes ^ Math.imul(batch.estimatedTokens, 101) ^ batch.items.length
  }
  return { hash, seen, batchCount }
}

function sample(run, expected) {
  globalThis.gc()
  const before = performance.now()
  const result = run()
  const elapsed = performance.now() - before
  assert.deepEqual(result, expected)
  return elapsed
}

function measure(current, before) {
  const expected = before()
  assert.deepEqual(current(), expected)
  before()
  current()
  const samples = []
  const baselineSamples = []
  for (let index = 0; index < 5; index++) {
    if (index % 2 === 0) {
      baselineSamples.push(sample(before, expected))
      samples.push(sample(current, expected))
    } else {
      samples.push(sample(current, expected))
      baselineSamples.push(sample(before, expected))
    }
  }
  const median = values => values.toSorted((a, b) => a - b)[2]
  const ratio = samples.map((elapsed, index) => elapsed / baselineSamples[index])
  return { samples, baselineSamples, median: median(samples), baselineMedian: median(baselineSamples),
    pairedRatio: median(ratio), ...expected }
}

async function main() {
  assert(backend && globalThis.gc, 'Run with --expose-gc and pass typescript, compatibility, native, or wasm')
  const dir = mkdtempSync(join(tmpdir(), 'sdk-rust-embedding-bench-'))
  try {
    const { estimateTokens } = await importFile('packages/core/src/embedding/limits.ts')
    const { planEmbeddingBatches: original } = await loadOriginal(dir)
    const candidate = backend === 'typescript' ? original : (await loadCurrent()).planEmbeddingBatches
    const work = {
      ordinary: workload(256, 300, 'Summarize these booking details. ', false),
      large: workload(2_048, 8, 'A context window with café ☃ and emoji 😀. '.repeat(64), false),
      custom: workload(256, 300, 'Customer adapter estimates these tokens. ', true),
    }
    const workloads = Object.fromEntries(Object.entries(work).map(([name, input]) => [
      name, measure(() => execute(candidate, estimateTokens, input), () => execute(original, estimateTokens, input)),
    ]))
    const artifacts = Object.fromEntries([glue, binary].filter(Boolean)
      .map(path => [path, statSync(resolve(workspace, path)).size]))
    console.log(JSON.stringify({
      backend, baseline, node: process.version, platform: process.platform, arch: process.arch, workloads, artifacts,
    }))
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}

await main()
