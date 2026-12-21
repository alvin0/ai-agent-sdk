// One isolated stream per child. Metadata only in the trace, no payloads.
import assert from 'node:assert/strict'
import { readFileSync, writeFileSync, writeSync } from 'node:fs'
import { writeHeapSnapshot } from 'node:v8'
import { registerHooks } from 'node:module'
import { resolve } from 'node:path'
import { loadSdk, engineStarts } from '../p1-agent-ab.mts'
import { root, file, define, registry, MiB } from '../arch16/common.mjs'
import { wasmStage } from '../../rust-build/common.mts'

assert.equal(process.env.ARCH17_GRANTED, '1')
const [lane, probe, mb = '20', cap = '512', target = '', variant = 'full'] = process.argv.slice(2)
const d = resolve('target/a17')
const profile = probe === 'alloc'
const prefix = [lane, probe, mb, cap, target, variant].join('-')
const total = Number(mb) * 64
const delta = 'z'.repeat(16384)
let received = 0
let stage = 'init'
let linear
let call = 0
let next = 0
let snapshot = false
const parse = JSON.parse
const stringify = JSON.stringify
const out = row => writeSync(1, stringify(row) + '\n')
function sample() {
  const { rss, heapUsed, external, arrayBuffers } = process.memoryUsage()
  return [rss, heapUsed, external, arrayBuffers, linear?.buffer.byteLength, process.resourceUsage().maxRSS * 1024]
}
function mark(name, detail = {}) {
  stage = name
  if (profile && lane === "native") writeSync(3, Buffer.alloc(44 * 8))
  out({ stage, call, received, memory: sample(), ...detail })
  if (probe === 'snap' && name === target && !snapshot) {
    snapshot = true
    writeHeapSnapshot(resolve(d, prefix + '.heapsnapshot'))
  }
}
Error.stackTraceLimit = 40
globalThis.fetch = () => { throw Error('offline') }
globalThis.heap17 = (old, ptr, size, live) => {
  const stack = size >= 262144 ? new Error().stack.split('\n').filter(l => l.includes('wasm-function')) : []
  out({ old, ptr, size, live, call, stage, linear: linear?.buffer.byteLength, stack })
}
const events = {}
const widths = {}
const units = new Map()
function measure(value, path = '') {
  if (typeof value === 'string') {
    if (value.length >= MiB) units.set(path, value.length)
  } else if (value && typeof value === 'object') {
    for (const k of Object.keys(value)) measure(value[k], path + '.' + k)
  }
}
if (probe === 'sizes' || probe === 'snap') {
  JSON.parse = function (s, ...args) {
    const value = parse(s, ...args)
    if (typeof s === 'string' && s.length >= MiB) {
      units.clear()
      measure(value)
      mark('parse' + ++next, { bytes: s.length, paths: [...units] })
      assert(s.length >= MiB) // Keep the input rooted across the snapshot.
    }
    return value
  }
}
if (probe === "snap" && lane === "typescript") {
  JSON.stringify = function (v, ...args) {
    const encoded = stringify(v, ...args)
    if (encoded?.length >= MiB && v?.type) mark("encode-" + v.type)
    return encoded
  }
}
let calls = 0, input = 0, output = 0, maxOutput = 0
if (probe === 'sizes' && lane === 'typescript') {
  // TS RunEventBuffer stores {value,bytes} and clears consumed array slots.
  const push = Array.prototype.push
  Array.prototype.push = function (...args) {
    const item = args[0]
    if (args.length === 1 && item?.bytes >= MiB && item.value?.type) {
      const prior = this.reduce((sum, x) => sum + (x?.bytes ?? 0), 0)
      out({ queue: item.value.type, bytes: item.bytes, prior })
    }
    return Reflect.apply(push, this, args)
  }
}
const sdk = await loadSdk(lane, binding => {
  const p = binding.AgentSessionEngine.prototype
  for (const k of Object.getOwnPropertyNames(p)) {
    const prop = Object.getOwnPropertyDescriptor(p, k)
    if (k === 'constructor' || !prop.writable || typeof prop.value !== 'function') continue
    p[k] = function (...args) {
      const size = args.reduce((a, x) => typeof x === 'string' ? a + x.length : a, 0)
      const key = k + ':' + ++calls
      call = calls
      input += size
      const log = size >= MiB || received >= total - 1 || calls < 3
      stage = 'enter-' + key
      if (log) mark(stage, { input: size })
      const v = prop.value.apply(this, args)
      const length = typeof v === 'string' ? v.length : 0
      maxOutput = Math.max(maxOutput, length)
      output += length
      if (log || length >= MiB) mark('leave-' + key, { output: length })
      return v
    }
  }
  return binding
}, profile ? d : undefined)
if (lane === 'wasm') {
  linear = (await import(file(profile ? resolve(d, 'sdk-wasm') : wasmStage, 'sdk.js'))).initSync().memory
}
if (profile && lane === 'native') {
  writeFileSync(resolve(d, prefix + '.maps'), readFileSync('/proc/self/maps','utf8').split('\n').filter(s => s.endsWith('/sdk.node')).join('\n'))
}
const hooks = registerHooks({
  resolve(name, ctx, next) {
    const match = /^@alvin0\/ai-agent-sdk-core(?:\/(embedding|provider))?$/.exec(name)
    return match ? { url: file(root(lane), 'packages/core/dist', (match[1] ?? 'index') + '.js'), shortCircuit: true } : next(name, ctx)
  },
})
const { parseSse } = await import(file(root(lane), 'packages/provider-http/dist/index.js'))
hooks.deregister()
const frame = Buffer.from('data: ' + stringify({ text: delta }) + '\n\n')
let sent = 0
const source = new ReadableStream({ pull(controller) {
  if (sent === total) return controller.close()
  controller.enqueue(Uint8Array.from(frame))
  sent++
} })
const routes = registry(sdk, async function* () {
  if (variant !== 'block') {
    for await (const e of parseSse(source)) {
      const { text } = parse(e.data)
      yield { type: 'text-delta', index: 0, text }
    }
  }
  mark('beforeBlock')
  if (variant !== 'deltas') yield { type: 'block-end', index: 0, block: { type: 'text', text: delta.repeat(total) } }
  mark('afterBlock')
  yield { type: 'finish', reason: { kind: 'stop' } }
  mark('afterFinish')
})
const session = define(sdk).createSession({
  registry: routes, historyLimits: { maxEntryBytes: 64 * MiB, maxBytes: 128 * MiB },
  eventBufferLimits: { maxBytes: Number(cap) * MiB }, runtimeLimits: { maxModelResponseBytes: 96 * MiB },
})
global.gc()
mark('base')
const run = session.stream('Check.')
const done = Promise.allSettled([run.result, run.report])
let failure
try {
  for await (const e of run) {
    events[e.type] = (events[e.type] ?? 0) + 1
    if (probe === 'sizes') widths[e.type] = (widths[e.type] ?? 0) + Buffer.byteLength(stringify(e))
    if (e.type === 'text-delta') {
      assert.equal(e.text, delta)
      received++
      if (received === 1 || received % 320 === 0) mark('delta' + received)
    } else mark(e.type)
  }
} catch (e) {
  failure = e.message
}
const [result, report] = await done
mark('settled', { events, widths, calls, input, output, maxOutput, failure, status: report.value?.status })
if (!failure) {
  assert.equal(result.value.text.length, total * delta.length)
  if (variant !== 'block') assert.equal(received, total)
} else assert.match(failure, /buffer exceeded/)
await session.close()
if (lane !== 'typescript') assert.equal(engineStarts.AgentSessionEngine, 1)
mark('closed')
if (probe === 'snap') assert(snapshot, target)
