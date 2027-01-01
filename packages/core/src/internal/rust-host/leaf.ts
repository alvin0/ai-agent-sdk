import type { BackgroundDrainRequest, BackgroundDrainHost } from '../../primitives/background-drain.ts'
import type { BusOptions, QueueEntry } from '../../observability/bus-types.ts'
import { callSyncEffect } from './policy.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'
export { callSyncEffect } from './policy.ts'

type LeafBinding = 'leafPolicy' | 'LeafAssembler' | 'LeafObservationQueue'

export function requireLeafBinding<K extends LeafBinding>(name: K) {
  const binding = requireRustRuntime()[name]
  if (typeof binding !== 'function') throw new Error('@alvin0/ai-agent-sdk-core requires the Core leaf Rust bindings')
  return binding
}

export function leafPolicy<T, Payload = unknown>(
  operation: string, input: unknown, dispatch?: (kind: string, input: Payload) => unknown,
): T {
  return callSyncEffect(requireLeafBinding('leafPolicy'), operation, input, dispatch)
}

/** Carry exceptional doubles through JSON without coercing other values. */
export function numberFact(value: unknown): number | string | null {
  if (typeof value !== 'number') return null
  if (Object.is(value, -0)) return '-0'
  return Number.isFinite(value) ? value : String(value)
}

function backoff(now: () => number) {
  let state = { failures: 0, resumeAt: 0 }
  return (action: string): unknown => {
    if (action === 'failures') return state.failures
    if (action === 'sample') return { resumeAt: state.resumeAt, now: numberFact(now()) }
    const result = leafPolicy<typeof state>('drainBackoff', { action, state }, () => numberFact(now()))
    if (action !== 'fail' && action !== 'succeed') return result ?? undefined
    state = result
    return undefined
  }
}

type Backoff = ReturnType<typeof backoff>
function earliest(states: Map<unknown, Backoff>, keys: Iterable<unknown>, hasWork: (key: unknown) => boolean) {
  const iterator = keys[Symbol.iterator]()
  let row: IteratorResult<unknown>
  return leafPolicy('drainEarliest', null, op => {
    if (op === 'next') { row = iterator.next(); return !row.done }
    if (op === 'resumesAt') return states.get(row.value)?.('resumesAt')
    return hasWork(row.value)
  }) ?? undefined
}

function pacing(now: () => number) {
  const states = new Map<unknown, Backoff>()
  function failed(keys: Iterable<unknown>) {
    for (const id of keys) {
      const state = states.get(id) ?? backoff(now)
      states.set(id, state)
      state('fail')
    }
  }
  return (action: string, key: unknown, work: (key: unknown) => boolean) => {
    if (action === 'failing') return states.has(key)
    if (action === 'delivered') return states.delete(key)
    if (action === 'earliestResume') return earliest(states, key as Iterable<unknown>, work)
    if (action === 'failed') return failed(key as Iterable<unknown>)
    const state = states.get(key)
    if (action === 'paused') return !!state?.('paused')
    return leafPolicy(action === 'down' ? 'drainDown' : 'drainTentative', state?.('failures'))
  }
}

export function backgroundDrain<T>(kind: string, now: () => number, host?: BackgroundDrainHost<T>) {
  if (kind === 'backoff') return backoff(now)
  if (kind === 'pacing') return pacing(now)
  return bindDrain(now, host!)
}

/** Share the drain's current clock reading with synchronous queue probes. */
export function drainClock(now: () => number) {
  let reading = 0
  return { sample: () => (reading = now()), current: () => reading }
}

function bindDrain<T>(now: () => number, host: BackgroundDrainHost<T>) {
  let queued = false, stopped = false, force = false
  let timer: ReturnType<typeof setTimeout> | undefined
  const pause = backoff(now)
  function request(value: boolean) {
    const state = { queued, force: value, pause: undefined as unknown }
    if (!queued && !stopped && host.canDrain() === true) state.pause = pause('sample')
    const action = leafPolicy<'upgrade' | 'enqueue' | 'wake' | null>('drainRequest', state,
      () => host.hasBacklog(value))
    if (action === 'upgrade') force = true
    if (action === 'wake') resume(state.pause)
    if (action === 'enqueue') { queued = true; force = value; host.enqueue(step) }
  }
  function resume(sample?: unknown) {
    if (timer !== undefined || stopped) return
    const state = { pause: sample ?? pause('sample'), exporter: host.resumeAt?.() }
    const delay = leafPolicy<number | string | null>('drainWake', state, () => numberFact(now()))
    if (delay !== null) schedule(Number(delay))
  }
  function schedule(delay: number) {
    timer = setTimeout(() => { timer = undefined; request(true) }, delay)
    ;(timer as { unref?(): void }).unref?.()
  }
  async function step() {
    let targets: T | undefined, yielded = false, outcome
    const start = leafPolicy<{ force: boolean } | null>('drainStart', null, (op, value) => {
      if (op !== 'targets') return effect(op, value)
      targets = host.stepTargets()
      return targets !== undefined
    })
    if (!start) return
    try { outcome = await host.flush(targets!, () => (yielded = host.foregroundWaiting())) }
    catch { outcome = null }
    leafPolicy('drainDone', { force: start.force, yielded, outcome }, effect)
  }
  function effect(op: string, value: unknown): unknown {
    switch (op) {
      case 'canDrain': return host.canDrain()
      case 'dequeue': { const prior = force; force = queued = false; return prior }
      case 'request': return request(value === true)
      case 'wake': return resume()
      default: return pause(op)
    }
  }
  return (action: string, input: BackgroundDrainRequest) => {
    if (action === 'request') return request(input.force === true)
    stopped = true
    clearTimeout(timer)
    timer = undefined
  }
}

export function createObservationQueue({ maxQueueEvents, maxQueueBytes, maxBatchEvents, maxBatchBytes }: BusOptions) {
  return new (requireLeafBinding('LeafObservationQueue'))(maxQueueEvents, maxQueueBytes, maxBatchEvents, maxBatchBytes)
}

export function observationQueue(options: BusOptions) {
  const queue = createObservationQueue(options)
  const entries = new Map<number, QueueEntry>()
  const keys = new WeakMap<QueueEntry, number>()
  let bytes: number | undefined
  function apply<T>(op: string, input?: unknown): T {
    if (bytes !== undefined) throw new Error('Observation queue is closed')
    return callSyncEffect(queue.apply.bind(queue), op, input)
  }
  function selection(op: string, value: unknown, other: unknown, exporter: unknown) {
    const list = (ids: unknown) => Array.from(ids as Iterable<string>)
    if (op === 'select') return apply<number[]>(String(value), [list(other), exporter]).map(id => entries.get(id))
    if (op === 'targetPending') return apply(op, [list(value)])
    if (op === 'stepIds') return new Set(apply<string[]>(op, [value, list(other)]))
    if (op === 'ids' || op === 'checkpoint') {
      const ids = apply<string[] | null>(op, value)
      return ids ? new Set(ids) : undefined
    }
    if (op === 'get' || op === 'admission') {
      const key = apply<number | true>(op, value)
      return key === true ? key : entries.get(key)
    }
    return apply(op, value)
  }
  function inspect(op: string) {
    if (op === 'size') return entries.size
    if (op === 'iterate') return entries.values()
    if (op === 'close') { bytes ??= apply<number>('bytes'); return undefined }
    return bytes ?? apply(op)
  }
  return (op: string, input?: unknown[]) => {
    if (input === undefined) return inspect(op)
    const [value, other, exporter] = input
    const entry = value as QueueEntry
    switch (op) {
      case 'add': {
        const { eventId, priority, sequence, correlation: { runId } } = entry.event
        const id = apply<number>(op, { eventId, priority, sequence, runId,
          bytes: entry.bytes, pending: [...entry.pending] })
        entries.set(id, entry)
        keys.set(entry, id)
        return undefined
      }
      case 'delete': return apply(op, keys.get(entry)) && entries.delete(keys.get(entry)!)
      case 'settle': return apply(op, [keys.get(entry), other])
      case 'pending': return apply(op, keys.get(entry)) ?? []
      default: return selection(op, value, other, exporter)
    }
  }
}
