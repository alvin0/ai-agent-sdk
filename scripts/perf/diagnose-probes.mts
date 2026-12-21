import { createHook } from 'node:async_hooks'
import { performance } from 'node:perf_hooks'
import { serialize } from 'node:v8'

type Time = { count: number; totalMs: number; selfMs: number }
type Size = { count: number; bytes: number; maxBytes: number; elapsedMs: number; buckets: Record<string, number> }
type Counters = {
  entries: Record<string, Time>
  families: Record<string, Time>
  syncEffects: Record<string, number>
  asyncInit: Record<string, number>
  asyncBefore: Record<string, number>
  scheduling: Record<string, number>
  encoding: Record<string, Size>
}

function increment(counts: Record<string, number>, key: string) {
  counts[key] = (counts[key] ?? 0) + 1
}

function size(counts: Record<string, Size>, key: string, bytes: number, elapsedMs: number) {
  const value = counts[key] ??= { count: 0, bytes: 0, maxBytes: 0, elapsedMs: 0, buckets: {} }
  value.count++
  value.bytes += bytes
  value.elapsedMs += elapsedMs
  value.maxBytes = Math.max(value.maxBytes, bytes)
  increment(value.buckets, bytes < 256 ? '<256' : bytes < 1024 ? '256–1023' : bytes < 4096 ? '1024–4095' : '4096+')
}

let active: Counters | undefined
let elapsedChild = 0
let depth = 0
const resources = new Map<number, string>()
const hook = createHook({
  init(id, type) {
    if (!active) return
    increment(active.asyncInit, type)
    resources.set(id, type)
  },
  before(id) {
    const type = resources.get(id)
    if (active && type) increment(active.asyncBefore, type)
  },
  destroy(id) { resources.delete(id) },
})

function recordTime(counts: Record<string, Time>, key: string, elapsed: number) {
  const entry = counts[key] ??= { count: 0, totalMs: 0, selfMs: 0 }
  entry.count++
  entry.totalMs += elapsed
  entry.selfMs += Math.max(0, elapsed - elapsedChild)
}

function measureEntry<T>(key: string, call: () => T, family?: unknown): T {
  const running = active
  if (!running) return call()
  const parentChild = elapsedChild
  const start = performance.now()
  elapsedChild = 0
  depth++
  try { return call() } finally {
    const elapsed = performance.now() - start
    recordTime(running.entries, key, elapsed)
    if (typeof family === 'string') recordTime(running.families, key + ' / ' + family, elapsed)
    depth--
    elapsedChild = depth ? parentChild + elapsed : 0
  }
}

const visited = new WeakSet<object>()
const dispatch = new Set(['coreJsGlue', 'agentJsBridge', 'agentPolicy', 'observationPolicy'])
const synchronousPolicies = new Set(['agentPolicy', 'leafPolicy', 'observationPolicy', 'TeamSurface.dispatch'])

function invokeEntry(name: string, target: Function, self: unknown, args: unknown[]) {
  const [operation, , effect] = args
  const counters = active
  if (counters && synchronousPolicies.has(name) && typeof operation === 'string' && typeof effect === 'function') {
    args = [...args]
    args[2] = new Proxy(effect, {
      apply(callback, receiver, inputs) {
        increment(counters.syncEffects, name + ' / ' + operation)
        return Reflect.apply(callback, receiver, inputs)
      },
    })
  }
  return measureEntry(name, () => Reflect.apply(target, self, args), dispatch.has(name) ? operation : undefined)
}
type OperationRow = [module: string, operation: string, count: number]
type DiagnosticBinding = {
  startJsDiagnostics: () => void
  takeJsDiagnostics: () => string
}
const diagnosticBindings = new Map<object, DiagnosticBinding>()

export function instrumentBinding<T extends Record<string, unknown>>(binding: T): T {
  const wrapped: Record<string, unknown> = {}
  if (typeof binding.startJsDiagnostics === 'function' && typeof binding.takeJsDiagnostics === 'function') {
    diagnosticBindings.set(binding, {
      startJsDiagnostics: binding.startJsDiagnostics as DiagnosticBinding['startJsDiagnostics'],
      takeJsDiagnostics: binding.takeJsDiagnostics as DiagnosticBinding['takeJsDiagnostics'],
    })
  }
  for (const [name, entry] of Object.entries(binding)) {
    if (typeof entry !== 'function') {
      wrapped[name] = entry
      continue
    }
    const prototype = entry.prototype as object | undefined
    if (prototype && !visited.has(prototype)) {
      visited.add(prototype)
      for (const [method, descriptor] of Object.entries(Object.getOwnPropertyDescriptors(prototype))) {
        if (method === 'constructor' || !descriptor.configurable || typeof descriptor.value !== 'function') continue
        Object.defineProperty(prototype, method, { ...descriptor, value: new Proxy(descriptor.value, {
          apply(target, self, args) { return invokeEntry(name + '.' + method, target, self, args) },
        }) })
      }
    }
    wrapped[name] = new Proxy(entry, {
      apply(target, self, args) { return invokeEntry(name, target, self, args) },
      construct(target, args, derived) {
        return measureEntry('new ' + name, () => Reflect.construct(target, args, derived))
      },
    })
  }
  return wrapped as T
}

function wrap<T extends object, K extends keyof T>(owner: T, name: K,
  apply: (target: Function, self: unknown, args: unknown[]) => unknown,
) {
  const original = owner[name]
  if (typeof original !== 'function') throw new TypeError('Expected callable Node operation')
  owner[name] = new Proxy(original, { apply }) as T[K]
  return () => { owner[name] = original }
}

export function installHostProbes() {
  const scheduling = <T extends object, K extends keyof T & string>(owner: T, name: K) =>
    wrap(owner, name, (target, self, args) => {
      if (active) increment(active.scheduling, name)
      return Reflect.apply(target, self, args)
    })
  const restore = [
    wrap(JSON, 'stringify', (target, self, args) => {
      const start = active ? performance.now() : 0
      const output = Reflect.apply(target, self, args)
      if (active) size(active.encoding, 'stringify', typeof output === 'string' ? Buffer.byteLength(output) : 0, performance.now() - start)
      return output
    }),
    wrap(JSON, 'parse', (target, self, args) => {
      if (!active) return Reflect.apply(target, self, args)
      const start = performance.now()
      try { return Reflect.apply(target, self, args) } finally {
        size(active.encoding, 'parse', typeof args[0] === 'string' ? Buffer.byteLength(args[0]) : 0, performance.now() - start)
      }
    }),
    wrap(globalThis, 'structuredClone', (target, self, args) => {
      const start = active ? performance.now() : 0
      const output = Reflect.apply(target, self, args)
      if (active) {
        const elapsed = performance.now() - start
        let bytes = 0
        try { bytes = serialize(output).byteLength } catch { increment(active.scheduling, 'cloneSizeUnavailable') }
        size(active.encoding, 'structuredClone', bytes, elapsed)
      }
      return output
    }),
    scheduling(globalThis, 'setTimeout'),
    scheduling(globalThis, 'setImmediate'),
    scheduling(globalThis, 'queueMicrotask'),
    scheduling(process, 'nextTick'),
  ]
  return () => { for (const undo of restore) undo() }
}

export async function diagnose(run: () => unknown) {
  const counters: Counters = { entries: {}, families: {}, syncEffects: {}, asyncInit: {}, asyncBefore: {}, scheduling: {}, encoding: {} }
  for (const binding of diagnosticBindings.values()) binding.startJsDiagnostics()
  hook.enable()
  active = counters
  const start = performance.now()
  try {
    const output = await run()
    const tracedMs = performance.now() - start
    active = undefined
    const rustOperations = diagnosticBindings.size === 0 ? null : Array.from(diagnosticBindings.values())
      .flatMap(binding => JSON.parse(binding.takeJsDiagnostics()) as OperationRow[])
    return { output, tracedMs, counters, rustOperations }
  } finally {
    active = undefined
    hook.disable()
    resources.clear()
  }
}
