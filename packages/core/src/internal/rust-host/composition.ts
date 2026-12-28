import type { DiagnosticRing, DiagnosticRingOptions,
  DiagnosticRingSnapshot } from '../../composition/diagnostics/ring.ts'
import type { DeliveryQueueOptions, DeliveryQueueStoreHooks,
  DeliveryQueueStore } from '../../composition/queue/store.ts'
import type { DeliveryStaging } from '../../composition/delivery/staging.ts'
import type { DeliveryQueueEntry, DeliveryQueueSnapshot, QueueAdmission } from '../../composition/queue/types.ts'
import type { RunTerminalRecord } from '../../composition/exporter/delivery-types.ts'
import type { ObservationEvent } from '../../observation/index.ts'
import { getRustRuntime } from '../rust-runtime/index.ts'
import { runRustTask } from './executor.ts'
import { createRustHost, type RustCallback } from './host.ts'
import { policyInput, runRustPolicy, type PolicyFault } from './policy.ts'

export function requireCompositionRuntime() {
  const runtime = getRustRuntime()
  if (!runtime?.compositionPolicy || !runtime.compositionTask || !runtime.CompositionQueue
    || !runtime.CompositionAttempt) {
    throw new Error('The @alvin0/ai-agent-sdk-core package requires the Rust runtime for composition')
  }
  return runtime
}

export function bindCompositionMethods(
  target: object, dispatch: (state: object, method: string, ...args: unknown[]) => unknown,
  state: object, names: readonly string[], enumerable: boolean,
): void {
  for (const name of names) {
    Object.defineProperty(target, name, {
      value: dispatch.bind(undefined, state, name), configurable: true, writable: true, enumerable,
    })
  }
}

export function compositionPolicy<T>(
  operation: string, input: unknown, effect?: (kind: string, payload: unknown) => unknown,
  rehydrate?: (fault: PolicyFault) => unknown,
): T {
  return runRustPolicy(requireCompositionRuntime().compositionPolicy, operation, input, effect, rehydrate)
}

export function compositionTask<T>(operation: string, input: unknown, name: string, invoke: RustCallback): Promise<T> {
  const task = requireCompositionRuntime().compositionTask(operation, policyInput(input))
  return runRustTask(task, createRustHost({ callbacks: new Map([[name, invoke]]) })) as Promise<T>
}

/** Tag values outside the JSON scalar domain without reading host objects. */
export function scalar(value: unknown): unknown {
  if (value == null || typeof value === 'string' || typeof value === 'boolean') return value
  if (typeof value === 'number' && Number.isFinite(value)) return value
  return typeof value === 'number' || typeof value === 'bigint' ? { type: typeof value, value: String(value) }
    : { type: typeof value }
}

export function compositionSteps<T>(operation: string, effects: Readonly<Record<string, (input: never) => unknown>>,
  facts: unknown = null): Promise<T> {
  return compositionTask(operation, facts, 'composition', payload => {
    const [kind, input] = payload as [string, never]
    const callback = Object.hasOwn(effects, kind) ? effects[kind] : undefined
    return Reflect.apply(callback!, effects, [input])
  })
}

export function install(owner: object, methods: object) {
  for (const [key, value] of Object.entries(methods)) {
    Object.defineProperty(owner, key, { value, configurable: true, writable: true })
  }
}

export function createQueue(owner: DeliveryQueueStore, options: DeliveryQueueOptions, hooks: DeliveryQueueStoreHooks,
  Invalid: new () => Error) {
  try {
    const limits = compositionPolicy<Required<DeliveryQueueOptions>>('queueLimits', null,
      (_, key) => scalar(options[key as keyof DeliveryQueueOptions]))
    const queue = new (requireCompositionRuntime().CompositionQueue)(JSON.stringify(limits), hooks.retain !== false)
    const { content, maxBatchEvents, maxBatchBytes } = limits
    Object.assign(owner, { content, maxBatchEvents, maxBatchBytes })
    return queue
  } catch { throw new Invalid() }
}

export function installStore({ owner, entries, ordinals, staging }: {
  owner: DeliveryQueueStore; entries: Map<number, DeliveryQueueEntry>; ordinals: WeakMap<DeliveryQueueEntry, number>
  staging: DeliveryStaging
}, { apply, bytes, admit }: {
  apply: <T>(op: string, value?: unknown) => T; bytes: () => number
  admit: (kind: DeliveryQueueEntry['kind'], input: DeliveryQueueEntry['item']) => QueueAdmission
}) {
  const select = (op: string, input?: unknown) => apply<number[]>(op, input).map(id => entries.get(id)!)
  const ordinal = (entry: DeliveryQueueEntry) => ordinals.get(entry)
  const update = (op: string) => (rows: readonly DeliveryQueueEntry[]) => {
    const ids = rows.map(ordinal)
    apply(op, ids)
    if (op === 'remove') ids.forEach(id => entries.delete(id!))
  }
  Object.defineProperties(owner, {
    isClosed: { get: () => apply('closed'), configurable: true },
    batchEnvelopeBytes: { get: bytes, configurable: true },
  })
  install(owner, {
    hasBatchBacklog: () => apply('hasBatchBacklog'), hasNoBacklog: () => apply('hasNoBacklog'),
    underPressure: (fraction: number) => apply('underPressure', fraction),
    contains: (entry: DeliveryQueueEntry) => apply('contains', ordinal(entry)),
    admitRecord: (input: RunTerminalRecord) => admit('run-record', input),
    admitEvent: (input: ObservationEvent) => admit('event', input),
    activeEntries: (limit?: number) => Object.freeze(select('active', limit)),
    unprotectedEntries: (limit: number) => select('unprotected', limit),
    runEntries: (run: string, through?: number) => Object.freeze(select('run', [run, through])),
    stats: () => Object.freeze(apply<Omit<DeliveryQueueSnapshot, 'entries'>>('stats')),
    snapshot: () => Object.freeze({ ...owner.stats(), entries: owner.activeEntries() }),
    protect: update('protect'), unprotect: update('unprotect'), remove: update('remove'),
    seal() { apply('seal'); staging.seal() },
  })
}

export function bindDiagnostics(owner: DiagnosticRing, options: DiagnosticRingOptions, h: {
  serializedEventBytes(event: ObservationEvent): number; isPreparedEvent(event: ObservationEvent): boolean
  reusablePreparedEventBytes(event: ObservationEvent): number | undefined; count(n: number): number
  DeliveryDataError: new () => Error; DIAGNOSTIC_LIMITS: { events: number; bytes: number }
}) {
  const Budget = requireCompositionRuntime().DiagnosticRingBudget
  if (!Budget) throw new Error('The @alvin0/ai-agent-sdk-core package requires the Rust diagnostic ring')
  let budget: InstanceType<typeof Budget>, closed: DiagnosticRingSnapshot | undefined
  try {
    budget = new Budget(h.count(options.maxEvents ?? h.DIAGNOSTIC_LIMITS.events),
      h.count(options.maxBytes ?? h.DIAGNOSTIC_LIMITS.bytes))
  } catch { throw new h.DeliveryDataError() }
  const rows: ObservationEvent[] = []
  function snapshot() {
    if (closed) return closed
    const [retainedBytes = 0, evictedEvents = 0, evictedBytes = 0] = budget.counters()
    return Object.freeze({ events: Object.freeze(rows.slice()), retainedEvents: rows.length,
      retainedBytes, evictedEvents, evictedBytes })
  }
  install(owner, {
    snapshot,
    record(event: ObservationEvent) {
      if (!h.isPreparedEvent(event)) throw new h.DeliveryDataError()
      const size = h.reusablePreparedEventBytes(event) ?? h.serializedEventBytes(event)
      if (closed) return false
      const remove = budget.record(size)
      if (remove < 0) return false
      rows.splice(0, remove)
      rows.push(event)
      return true
    },
    seal() { if (!closed) { closed = snapshot(); budget.free?.() } },
  })
}
