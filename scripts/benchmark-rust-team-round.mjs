import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, resolve } from 'node:path'
import { performance } from 'node:perf_hooks'
import { fileURLToPath, pathToFileURL } from 'node:url'

const script = fileURLToPath(import.meta.url)
const rounds = 5
const teamIterations = 2_000
const projectionIterations = 60_000
const canonicalIterations = 20_000

async function installBackend(root, dist, backend) {
  const runtime = await import(pathToFileURL(resolve(dist, 'internal/rust-runtime/index.js')))
  if (backend === 'native') {
    const report = process.report.getReport()
    const suffix = process.platform === 'linux' ? `-${report.header.glibcVersionRuntime ? 'gnu' : 'musl'}`
      : process.platform === 'win32' ? '-msvc' : ''
    const carrier = `${process.platform}-${process.arch}${suffix}`
    runtime.installRustRuntime('native', createRequire(import.meta.url)(resolve(root, 'rust/npm', carrier, 'sdk.node')))
  } else {
    const edge = resolve(dist, '../dist-edge')
    const binding = await import(pathToFileURL(resolve(edge, 'sdk.js')))
    binding.initSync({ module: readFileSync(resolve(edge, 'sdk_bg.wasm')) })
    runtime.installRustRuntime('wasm', binding)
  }
  assert.equal(runtime.rustRuntimeBackend(), backend)
}

async function measure(root, backend) {
  const dist = resolve(root, 'packages/core/dist')
  if (backend !== 'typescript') await installBackend(root, dist, backend)
  const { TeamResults } = await import(pathToFileURL(resolve(dist, 'agent/team/team-results.js')))
  const { History } = await import(pathToFileURL(resolve(dist, 'agent/history/history.js')))
  const { BlockAssembler } = await import(pathToFileURL(resolve(dist, 'stream/assembler.js')))
  const { classifyTextPhases, dropDuplicateToolCalls, textOf } =
    await import(pathToFileURL(resolve(dist, 'agent/loop/turn/content.js')))

  const text = 'Short worker report with task results.'.repeat(5)
  const batches = Array.from({ length: 64 }, () => Array.from({ length: 8 }, (_, index) => ({
    name: `worker-${index}`, status: 'idle', outcome: { kind: 'completed', text },
  })))
  const team = new TeamResults()
  const batch = batches[0]
  assert.deepEqual(team.take('lead', batch), batch.map(({ name }) => ({ worker: name, status: 'completed', text })))
  assert.deepEqual(team.take('lead', batch), [])
  team.clear()

  const tool = { type: 'tool-call', id: 'a', name: 'lookup', arguments: '{}' }
  const blocks = [{ type: 'text', text: 'the plan' }, tool, { ...tool },
    { type: 'text', text: 'more commentary' }, { type: 'text', phase: 'final-answer', text: 'answer' }]
  const history = new History()
  const sample = dropDuplicateToolCalls(classifyTextPhases(blocks), history)
  assert.deepEqual(sample.dropped, ['a'])
  assert.deepEqual(sample.blocks, [{ ...blocks[0], phase: 'commentary' }, tool,
    { ...blocks[3], phase: 'commentary' }, blocks[4]])
  assert.equal(textOf(sample.blocks), 'answer')

  const assembler = new BlockAssembler()
  assembler.push({ type: 'block-end', index: 17, block: blocks[0] })
  assembler.push({ type: 'block-end', index: 1,
    block: { type: 'native-tool-call', id: 'native', name: 'search', content: [] } })
  assembler.push({ type: 'block-end', index: 9, block: blocks[4] })
  assert.deepEqual(assembler.textBlocks(), [
    { index: 17, block: blocks[0], beforeNativeCall: true },
    { index: 9, block: blocks[4], beforeNativeCall: false },
  ])

  function receipts(iterations) {
    let count = 0
    for (let index = 0; index < iterations; index++) {
      const batch = batches[index % batches.length]
      const claimed = team.take('lead', batch)
      const duplicate = team.take('lead', batch)
      if (claimed.length !== 8 || duplicate.length !== 0) throw new Error('Team receipt drift')
      count += claimed.length
    }
    assert.equal(count, iterations * 8)
    team.clear()
  }

  function projection(iterations) {
    let count = 0
    for (let index = 0; index < iterations; index++) {
      const projected = dropDuplicateToolCalls(classifyTextPhases(blocks), history)
      count += projected.blocks.length + projected.dropped.length + textOf(projected.blocks).length
    }
    assert.equal(count, iterations * 11)
  }

  function canonical(iterations) {
    let count = 0
    for (let index = 0; index < iterations; index++) {
      const projected = assembler.textBlocks()
      count += projected.length + Number(projected[0].beforeNativeCall) - Number(projected[1].beforeNativeCall)
    }
    assert.equal(count, iterations * 3)
  }

  receipts(1_000)
  projection(12_000)
  canonical(6_000)
  const samples = []
  for (let round = 0; round < rounds; round++) {
    globalThis.gc()
    const receiptStart = performance.now()
    receipts(teamIterations)
    const receiptMs = performance.now() - receiptStart
    globalThis.gc()
    const projectionStart = performance.now()
    projection(projectionIterations)
    const projectionMicroseconds = (performance.now() - projectionStart) * 1_000 / projectionIterations
    globalThis.gc()
    const canonicalStart = performance.now()
    canonical(canonicalIterations)
    const canonicalMicroseconds = (performance.now() - canonicalStart) * 1_000 / canonicalIterations
    samples.push({ receiptMs, projectionMicroseconds, canonicalMicroseconds })
  }
  return samples
}

function median(samples) {
  return samples.toSorted((left, right) => left - right)[Math.floor(samples.length / 2)]
}

function summarize(rows) {
  return Object.fromEntries(Object.keys(rows[0]).map(key => [key, median(rows.map(row => row[key]))]))
}

const [first, second, third] = process.argv.slice(2)
if (first === '--child') {
  console.log(JSON.stringify(await measure(second, third)))
} else {
  assert(first && second, `Usage: ${script} <original-ts-worktree> <original-rust-worktree> [candidate-worktree]`)
  const candidate = third ?? resolve(dirname(script), '..')
  const lanes = [
    ['typescript', first, 'typescript'],
    ['before-native', second, 'native'],
    ['after-native', candidate, 'native'],
    ['before-wasm', second, 'wasm'],
    ['after-wasm', candidate, 'wasm'],
  ]
  const measurements = Object.fromEntries(lanes.map(([name]) => [name, []]))
  for (let rotation = 0; rotation < rounds; rotation++) {
    for (let offset = 0; offset < lanes.length; offset++) {
      const [name, root, backend] = lanes[(rotation + offset) % lanes.length]
      const child = spawnSync(process.execPath, ['--expose-gc', script, '--child', resolve(root), backend], {
        encoding: 'utf8',
      })
      assert.equal(child.status, 0, `${name}: ${child.stderr}`)
      measurements[name].push(summarize(JSON.parse(child.stdout)))
    }
  }
  const medians = Object.fromEntries(Object.entries(measurements).map(([name, rows]) => [name, summarize(rows)]))
  console.log(JSON.stringify({ node: process.version, platform: process.platform, arch: process.arch,
    medians, measurements }, null, 2))
}
