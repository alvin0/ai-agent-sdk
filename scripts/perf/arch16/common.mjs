import assert from 'node:assert/strict'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { setImmediate as tick } from 'node:timers/promises'
import { wasmStage, workspace } from '../../rust-build/common.mts'
import { loadSdk } from '../p1-agent-ab.mts'

export const lanes = ['typescript', 'native', 'wasm']
export const root = lane => lane === 'typescript' ? '/tmp/sdk-baseline-65bdc1d' : workspace
export const file = (...parts) => pathToFileURL(resolve(...parts)).href
export const now = () => performance.now()
export const MiB = 1024 ** 2
let linear
export async function install(lane) {
  assert(lanes.includes(lane))
  const sdk = await loadSdk(lane)
  if (lane === 'wasm') {
    // initSync returns the already installed instance's exports.
    linear = (await import(file(wasmStage, 'sdk.js'))).initSync().memory
    assert(linear instanceof WebAssembly.Memory)
  }
  return sdk
}

export function memory() {
  const { rss, heapUsed, heapTotal, external, arrayBuffers } = process.memoryUsage()
  return { rss, heapUsed, heapTotal, external, arrayBuffers, linear: linear?.buffer.byteLength ?? null }
}
export async function collect() {
  for (let i = 0; i < 2; i++) {
    await tick()
    global.gc()
  }
  await tick()
  return memory()
}
export function registry({ core }, generate) {
  const r = new core.ModelRegistry()
  r.registerAdapter(['benchmark'], new class extends core.ModelAdapter {
    stream(options) { return generate(options) }
  }())
  return r
}
export async function* text(answer = 'OK') {
  yield { type: 'text-delta', index: 0, text: answer }
  yield { type: 'block-end', index: 0, block: { type: 'text', text: answer } }
  yield { type: 'usage', usage: { inputTokens: 10, outputTokens: 1, totalTokens: 11 } }
  yield { type: 'finish', reason: { kind: 'stop' } }
}
export function define({ agent }, options = {}) {
  return agent.defineAgent({
    id: 'arch16', provider: 'benchmark', model: 'gpt-6-luna', mode: 'basic',
    instructions: 'Check the local record.', compaction: false, ...options,
  })
}
export function factory(sdk, generate = () => text()) {
  const definition = define(sdk)
  const routes = registry(sdk, generate)
  return () => definition.createSession({ registry: routes })
}
export async function turn(create) {
  const session = create()
  try {
    const result = await session.run('Check.')
    assert.equal(result.text, 'OK')
    assert.equal(result.outcome.reason.kind, 'completed')
  } finally {
    await session.close()
  }
}
export function median(xs) {
  const sorted = xs.toSorted((a, b) => a - b)
  return (sorted[Math.floor((xs.length - 1) / 2)] + sorted[Math.floor(xs.length / 2)]) / 2
}
