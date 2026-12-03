import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const workspace = fileURLToPath(new URL('..', import.meta.url))
const source = 'packages/core/src/agent'
const baseline = '50bf1500f0144602574e32d6882fc44b44488040'
const [backend, glue, binary] = process.argv.slice(2)
const importFile = path => import(pathToFileURL(resolve(workspace, path)))

async function original(directory, relativeFile) {
  const src = `${source}/${relativeFile}`
  const before = execFileSync('git', ['show', `${baseline}:${src}`], { cwd: workspace, encoding: 'utf8' })
  const rewritten = before.replace(/from '([.][^']+)'/g, (_, ref) =>
    `from '${pathToFileURL(resolve(workspace, dirname(src), ref)).href}'`)
  const target = join(directory, relativeFile.split('/').at(-1))
  writeFileSync(target, rewritten)
  return importFile(target)
}

async function fixtureImplementations(directory) {
  await configureBackend()
  if (backend === 'typescript') return {
    ...await original(directory, 'memory/memory.ts'),
    ...await original(directory, 'memory/surface-compaction.ts'),
    ...await original(directory, 'history/project.ts'),
  }
  return {
    ...await importFile(`${source}/memory/memory.ts`),
    ...await importFile(`${source}/memory/surface-compaction.ts`),
    ...await importFile(`${source}/history/project.ts`),
  }
}

async function configureBackend() {
  if (backend === 'typescript') return
  assert(glue, 'Native addon or WASM glue path required')
  const { installRustRuntime, rustRuntimeBackend } = await importFile(
    'packages/core/src/internal/rust-runtime/index.ts',
  )
  if (backend === 'native') {
    installRustRuntime('native', createRequire(import.meta.url)(resolve(workspace, glue)))
  } else {
    assert(backend === 'wasm' && binary, 'Pass WASM glue and binary paths')
    const binding = await importFile(glue)
    await binding.default({ module_or_path: readFileSync(resolve(workspace, binary)) })
    installRustRuntime('wasm', binding)
  }
  assert.equal(rustRuntimeBackend(), backend)
}

function memoryCycle(AgentMemory) {
  const limits = { maxItems: 3, maxItemChars: 4, maxStoredChars: 5 }
  const memory = new AgentMemory([], limits)
  const oddId = '\ud800'
  memory.remember({ id: oddId, kind: 'fact', content: '😀😀' })
  memory.remember({ id: oddId, kind: 'fact', content: 'x' })
  memory.remember({ id: 'memory-0025', kind: 'fact', content: '😀😀' })
  const restored = AgentMemory.fromSnapshot(memory.snapshot(), limits)
  restored.forget(oddId)
  restored.remember({ kind: 'fact', content: 'z' })
  restored.forget('memory-0025')
  restored.remember({ kind: 'fact', content: '😀' })
  return restored.items().map(item => item.id)
}

function prefixSurface(rows) {
  const text = { content: [{ type: 'text', text: 'Background fixture for context selection.' }] }
  const call = { content: [{ type: 'tool-call', id: 'call-1', name: 'fixture', arguments: '{}' }] }
  const result = { content: [{ type: 'tool-result', toolCallId: 'call-1', content: text.content }] }
  const messages = Array.from({ length: rows }, () => text)
  messages[2] = call
  messages[rows - 5] = result
  return messages.map((message, index) => ({ seq: index + 1, message }))
}

function revisionSurface(rows, replacements) {
  const message = { role: 'user', content: [{ type: 'text', text: 'history fixture' }] }
  const event = { kind: 'user', message }
  const entries = Array.from({ length: rows }, (_, index) => ({ seq: index + 1, event, surfaceOp: 'append' }))
  for (let index = 0; index < replacements; index++) {
    const target = rows - index * 3
    const surfaceOp = { op: 'replace', from: target, to: target, targets: [target] }
    entries.push({ seq: rows + index + 1, event, surfaceOp })
  }
  return entries
}

function repeat(operations, operation) {
  let last
  for (let index = 0; index < operations; index++) last = operation()
  return last
}

function measure(operation, verify) {
  verify(operation())
  operation()
  const samples = Array.from({ length: 5 }, () => {
    globalThis.gc()
    const before = performance.now()
    const result = operation()
    const elapsed = performance.now() - before
    verify(result)
    return elapsed
  })
  return { samples, median: samples.toSorted((a, b) => a - b)[2] }
}

async function main() {
  assert(backend && globalThis.gc, 'Run with --expose-gc and pass typescript, native, or wasm')
  const directory = mkdtempSync(join(tmpdir(), 'sdk-rust-memory-bench-'))
  try {
    const implementation = await fixtureImplementations(directory)
    const memoryCycles = 20_000
    const historyRows = 50_000
    const historyReplacements = 1_000
    const prefixRounds = 100
    const surface = prefixSurface(historyRows)
    const entries = revisionSurface(historyRows, historyReplacements)
    const expectedHistory = implementation.projectHistorySurface(entries)
    const project = () => backend === 'typescript'
      ? implementation.projectHistorySurface(entries)
      : implementation.projectStoredHistory(entries, true)
    const memoryMs = measure(
      () => repeat(memoryCycles, () => memoryCycle(implementation.AgentMemory)),
      ids => assert.deepEqual(ids, ['memory-26', 'memory-27']),
    )
    const prefixMs = measure(
      () => repeat(prefixRounds, () => implementation.selectCompactablePrefix(surface, 250)),
      selected => { assert.equal(selected.length, 2); assert.equal(selected[1], surface[1]) },
    )
    const historyMs = measure(project, actual => assert.deepEqual(actual, expectedHistory))
    const artifacts = Object.fromEntries([glue, binary].filter(Boolean)
      .map(path => [path, statSync(resolve(workspace, path)).size]))
    console.log(JSON.stringify({
      backend, baseline, node: process.version, platform: process.platform, arch: process.arch,
      memoryCycles, historyRows, historyReplacements, prefixRounds, memoryMs, prefixMs, historyMs, artifacts,
    }))
  } finally {
    rmSync(directory, { recursive: true, force: true })
  }
}

await main()
