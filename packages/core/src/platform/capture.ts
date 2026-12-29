import { leafPolicy } from '../internal/rust-host/leaf.ts'
import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import { timeoutValue, type UniversalFeature } from './config.ts'
import { UnsupportedRuntimeError } from './unsupported-error.ts'

export interface RuntimePlatform {
  monotonicNow(): number
  wallNow(): number
  randomHex(bytes: number): string
  controller(): AbortController
  after(milliseconds: number, callback: () => void): () => void
}

function feature<T>(name: UniversalFeature, read: () => T): T {
  try {
    const value = read()
    if (typeof value !== 'function') throw new Error('not callable')
    return value
  } catch { throw new UnsupportedRuntimeError(name) }
}

function randomHex(bytes: number, fill: (data: Uint8Array<ArrayBuffer>) => void): string {
  const runtime = requireRustRuntime()
  for (let attempt = 1; ; attempt++) {
    const data = new Uint8Array(bytes)
    try { fill(data) } catch { throw new UnsupportedRuntimeError('crypto.getRandomValues') }
    const result = runtime.randomDraw(String.fromCharCode(...data), 'platform', attempt)
    if (result == null) throw new UnsupportedRuntimeError('crypto.getRandomValues')
    if (result !== '') return result
  }
}

/** The nonstandard-size path validates the allocation bound before drawing. */
export function platform(operation: 'randomHex', bytes: number): string {
  let receiver: Crypto
  const fill = feature('crypto.getRandomValues', () => {
    receiver = globalThis.crypto
    return receiver.getRandomValues
  })
  return randomHex(leafPolicy(operation, typeof bytes === 'number' ? bytes : null),
    data => Reflect.apply(fill, receiver!, [data]))
}

function monotonicNow(receiver: Performance, now: Performance['now']): number {
  let value: number
  try { value = Reflect.apply(now, receiver, []) as number }
  catch { throw new UnsupportedRuntimeError('performance.now') }
  if (!Number.isFinite(value) || value < 0) throw new UnsupportedRuntimeError('performance.now')
  return value
}

/** Validate and capture the Universal baseline without constructing resources or reading plugins. */
export function capturePlatform(host: typeof globalThis): RuntimePlatform {
  const Controller = feature('AbortController', () => host.AbortController)
  feature('AbortSignal.any', () => host.AbortSignal.any)
  feature('AbortSignal.timeout', () => host.AbortSignal.timeout)
  feature('DOMException', () => host.DOMException)
  feature('ReadableStream', () => host.ReadableStream)
  feature('TextDecoder', () => host.TextDecoder)
  feature('TextEncoder', () => host.TextEncoder)
  feature('URL', () => host.URL)
  let randomReceiver: Crypto
  const fill = feature('crypto.getRandomValues', () => {
    randomReceiver = host.crypto
    return randomReceiver.getRandomValues
  })
  let clockReceiver: Performance
  const now = feature('performance.now', () => {
    clockReceiver = host.performance
    return clockReceiver.now
  })
  feature('structuredClone', () => host.structuredClone)
  const schedule = feature('timers', () => host.setTimeout)
  const cancel = feature('timers', () => host.clearTimeout)
  const wall = Date.now
  return Object.freeze({
    monotonicNow(): number {
      return monotonicNow(clockReceiver!, now)
    },
    wallNow: () => wall(),
    randomHex(bytes: number) {
      const size = bytes === 8 || bytes === 16 ? bytes
        : leafPolicy<number>('randomHex', typeof bytes === 'number' ? bytes : null)
      return randomHex(size, data => Reflect.apply(fill, randomReceiver!, [data]))
    },
    controller: () => new Controller(),
    after(milliseconds: number, callback: () => void): () => void {
      timeoutValue(milliseconds, true)
      let active = true
      const handle = Reflect.apply(schedule, host, [() => {
        if (!active) return
        active = false
        callback()
      }, milliseconds]) as ReturnType<typeof setTimeout>
      return () => {
        if (!active) return
        active = false
        Reflect.apply(cancel, host, [handle])
      }
    },
  })
}
