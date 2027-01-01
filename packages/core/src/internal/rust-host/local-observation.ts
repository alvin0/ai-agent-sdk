import { drainClock } from './leaf.ts'
import { compositionPolicy, createQueue, install, installStore } from './composition.ts'
import type { DeliveryStaging } from '../../composition/delivery/staging.ts'
import type { DeliveryQueueOptions, DeliveryQueueStoreHooks,
  DeliveryQueueStore } from '../../composition/queue/store.ts'
import type { DeliveryQueueEntry, QueueAdmission } from '../../composition/queue/types.ts'
import type { DeliveryQueueScheduler, DeliverySchedulerRuntime, QueueFlushReport,
  DeliverySchedulerHealth } from '../../composition/queue/scheduler.ts'
import type { RuntimeObservationExporterRegistration } from '../../composition/exporter/types.ts'
import type { BatchCheckpointReport, DeliveryCheckpoint } from '../../composition/delivery/checkpoint.ts'
import type { RunTerminalRecord } from '../../composition/exporter/delivery-types.ts'
import type { RuntimeResources } from '../../platform/resources.ts'
import type { BackgroundDrainRequest, DrainStepOutcome } from '../../primitives/background-drain.ts'
import type { CaptureReceipt, ObservationEvent, ObservationPort } from '../../observation/index.ts'
import type { DiagnosticRing, DiagnosticRingOptions,
  DiagnosticRingSnapshot } from '../../composition/diagnostics/ring.ts'
import { DIAGNOSTIC_LIMITS } from '../../composition/diagnostics/config.ts'
import { deliveryBatchEnvelopeBytes } from '../../composition/delivery/batch.ts'
import { count, DeliveryDataError } from '../../composition/delivery/data.ts'
import { prepareDeliveryEvent, preparedEventBytes, registerPreparedEvent,
  reusablePreparedEventBytes } from '../../composition/delivery/event.ts'
import { isRuntimeResource, type RuntimeObservationResource } from '../../composition/delivery/resource.ts'
import { serializedEventBytes } from '../../observation/privacy.ts'
import { deepFreeze } from '../../primitives/freeze.ts'
import { observationPacket } from './plain.ts'
import { hostEvent, registerRecordReceiver, type ObservationFields } from './observation.ts'

export interface LocalQueue {
  apply(operation: string, packet: string): string
  captureLocal(packet: string): string
}
type Store = { content: 'none' | 'metadata' }
type Handles = { queue: LocalQueue; entries: Map<number, DeliveryQueueEntry>; evict?: (id: number) => void }
const published = new WeakMap<LocalQueue, Map<number, ObservationEvent>>()
const stores = new WeakMap<Store, Handles>()
const ports = new WeakMap<object, LocalQueue>()
const { stringify, parse } = JSON
// Reentry invalidates the immediate scheduling decision from a single admission.
const backlog = new WeakMap<LocalQueue, boolean>()
const guarded = new WeakSet<LocalQueue>()
const pending = new WeakMap<LocalQueue, () => void>()

function standard() {
  return stringify === JSON.stringify && parse === JSON.parse &&
    !('toJSON' in Object.prototype) && !('toJSON' in Array.prototype)
}

// A diagnostic read or a different producer must see pending embedding records first.
function flush(queue: LocalQueue) {
  backlog.delete(queue)
  const send = pending.get(queue)
  if (pending.delete(queue)) send?.()
}

function installGuard(queue: LocalQueue) {
  const apply = queue.apply.bind(queue)
  return Reflect.defineProperty(queue, 'apply', { configurable: true, value(operation: string, packet: string) {
    flush(queue)
    return apply(operation, packet)
  } })
}

export function localObservationWriter(port: object, send: () => void) {
  const queue = ports.get(port)
  if (!queue || !standard()) return
  if (!guarded.has(queue) && !installGuard(queue)) return
  guarded.add(queue)
  return {
    reserve() {
      if (pending.get(queue) === send) return
      flush(queue)
      pending.set(queue, send)
    },
    release() { if (pending.get(queue) === send) flush(queue) },
    publish(packet: string) { return standard() && queue.captureLocal(packet) !== '' },
  }
}

export function retainLocalQueue(store: Store, queue: LocalQueue, entries: Handles['entries'] = new Map()): void {
  stores.set(store, { queue, entries })
}

const receivers = new WeakMap<LocalQueue, (entry: Accepted) => CaptureReceipt>()
type Retained = { backlog: boolean | null; receipt: CaptureReceipt
  evicted: number[]; eventId: string; admission: QueueAdmission }
type Accepted = CaptureReceipt | Retained
export function connectLocalQueue(port: ObservationPort, scheduler: DeliveryQueueScheduler, store: Store,
  checkpoint: (entry: Retained, signal?: AbortSignal) => Promise<CaptureReceipt>) {
  const queue = ports.get(port)
  if (!queue) return
  const release = (row: Retained) => {
    row.evicted.forEach(id => stores.get(store)?.evict?.(id))
    return row
  }
  function accept(row: Accepted, single = true) {
    if (!('receipt' in row)) return row
    if (single && row.backlog != null && guarded.has(queue!)) backlog.set(queue!, row.backlog)
    try {
      release(row)
      scheduler.requestDrain()
      return row.receipt
    } finally { backlog.delete(queue!) }
  }
  function submit(raw: string | false | undefined) {
    if (!raw) return
    flush(queue!)
    const packet = queue!.captureLocal(raw)
    return packet ? (parse(packet) as Accepted[])[0] : undefined
  }
  const send = (fields: ObservationFields) => submit(standard() && stringify([fields]))
  if (!guarded.has(queue) && installGuard(queue)) guarded.add(queue)
  receivers.set(queue, row => accept(row, false))
  const capture = port.capture
  port.capture = event => {
    const row = submit(standard() && observationPacket([event]))
    return row ? Object.freeze(accept(row)) : capture.call(port, event)
  }
  registerRecordReceiver(port, {
    take(engine, id, wait) {
      flush(queue)
      const row = parse(engine.captureLocal(queue, id)) as Accepted
      return wait && 'receipt' in row ? checkpoint(release(row)) : accept(row)
    },
    send(fields) { const row = send(fields); return row && accept(row) },
    checkpointFields(fields, signal) {
      const row = send(fields)
      if (!row) return port.checkpoint!(hostEvent(fields), signal)
      return 'receipt' in row ? checkpoint(release(row), signal) : Promise.resolve(row)
    },
  })
}

/** Only SDK data, never a user object with accessors. The packet is admitted atomically. */
export function captureLocalObservationEvents(
  port: unknown, events: readonly ObservationEvent[],
): readonly CaptureReceipt[] | undefined {
  const queue = ports.get(port as object)
  if (!queue || !standard()) return
  flush(queue)
  const packet = queue.captureLocal(stringify(events))
  if (!packet) return
  const accept = receivers.get(queue)
  const rows = parse(packet) as CaptureReceipt[]
  return deepFreeze(accept ? rows.map(accept) : rows)
}

type Snapshot = Omit<DiagnosticRingSnapshot, 'events'> & { events: (ObservationEvent | number)[]; slots: number[] }

function localRing(queue: LocalQueue, resource: RuntimeObservationResource): DiagnosticRing {
  const references = new Map<number, ObservationEvent>()
  const visible = new Map<number, ObservationEvent>()
  published.set(queue, visible)
  let closed = false
  function snapshot() {
    flush(queue)
    const { events, slots, ...stats } = parse(queue.apply('localSnapshot', 'null')) as Snapshot
    const retained = new Map<number, ObservationEvent>()
    const rows = events.map((event, i) => {
      if (typeof event === 'number') {
        const reference = references.get(event)
        if (!reference) throw new DeliveryDataError()
        return reference
      }
      const key = slots[i]!
      const old = visible.get(key)
      if (!old) Object.setPrototypeOf(event.correlation, null)
      const row = old ?? deepFreeze({ ...event, resource })
      retained.set(key, row)
      return row
    })
    visible.clear()
    retained.forEach((row, key) => visible.set(key, row))
    return Object.freeze({ events: Object.freeze(rows), ...stats })
  }
  return {
    snapshot,
    seal() { flush(queue); closed = true },
    record(event) {
      if (closed) return false
      flush(queue)
      const bytes = reusablePreparedEventBytes(event) ?? serializedEventBytes(event)
      const [id, retired] = parse(queue.apply('localReference', stringify(bytes))) as [number | null, number]
      for (const key of references.keys()) {
        if (key > retired) break
        references.delete(key)
      }
      if (id !== null) references.set(id, event)
      return id !== null
    },
  }
}

export function bindLocalDiagnostics(
  port: object, store: Store, resource: RuntimeObservationResource, options: DiagnosticRingOptions,
): DiagnosticRing | undefined {
  const queue = stores.get(store)?.queue
  if (!queue || !standard() || !isRuntimeResource(resource)) return
  try {
    queue.apply('initializeLocal', stringify({
      resource, content: store.content, envelope: deliveryBatchEnvelopeBytes(resource),
      maxEvents: count(options.maxEvents ?? DIAGNOSTIC_LIMITS.events),
      maxBytes: count(options.maxBytes ?? DIAGNOSTIC_LIMITS.bytes),
    }))
  } catch { return }
  ports.set(port, queue)
  return localRing(queue, resource)
}

type QueueHooks = {
  RuntimeResources: typeof import('../../platform/resources.ts').RuntimeResources
  createDeliveryBatch: typeof import('../../composition/delivery/batch.ts').createDeliveryBatch
  DeliveryCheckpoint: typeof import('../../composition/delivery/checkpoint.ts').DeliveryCheckpoint
  BackgroundDrain: typeof import('../../primitives/background-drain.ts').BackgroundDrain
  timeoutMs: number
}
type Item = number | [ObservationEvent, number, number | null]
type Selection = { key: number; items: number[]; events: Item[]; records: number[]; first: number }
type Plan = { batches?: Selection[]; forced?: string }
type Settlement = { retire: boolean; settled: number[]; stamp: boolean }
type Report = { info: Omit<QueueFlushReport, 'batches'>; step: DrainStepOutcome }
type Round = { key: number; deadline: number; signal?: AbortSignal | undefined; yieldBefore?: () => boolean }
type Apply = <T>(op: string, input?: unknown) => T
type Worker = ReturnType<typeof checkpoints>

function checkpoints(store: DeliveryQueueStore, resource: RuntimeObservationResource,
  registrations: readonly RuntimeObservationExporterRegistration[], resources: RuntimeResources, hooks: QueueHooks) {
  const { queue, entries } = stores.get(store)!
  const tasks = new Map<number, DeliveryCheckpoint>()
  const { platform } = resources
  const now = () => platform.monotonicNow()
  const apply: Apply = (op, input = null) => parse(queue.apply('delivery.' + op, stringify(input)))
  apply('open', registrations.map(({ requirement, boundary }) => ({ requirement, boundary })))
  function read(item: Item) {
    if (typeof item === 'number') return entries.get(item)!.item as ObservationEvent
    const [event, bytes, slot] = item
    const visible = published.get(queue)
    const previous = slot === null ? undefined : visible?.get(slot)
    if (!previous) Object.setPrototypeOf(event.correlation, null)
    const record = previous ?? deepFreeze({ ...event, resource })
    if (slot !== null) visible?.set(slot, record)
    return registerPreparedEvent(record, store.content, bytes)
  }
  function create({ key, items, events, records, first }: Selection) {
    const visible = published.get(queue)
    visible?.forEach((_, id) => { if (id < first) visible.delete(id) })
    const batch = hooks.createDeliveryBatch(resource, {
      events: events.map(read),
      records: records.map(id => entries.get(id)!.item as RunTerminalRecord),
    }, platform, { content: store.content, maxItems: store.maxBatchEvents, maxBytes: store.maxBatchBytes })
    const checkpoint = new hooks.DeliveryCheckpoint(batch, registrations, resources)
    apply('assign', items)
    tasks.set(key, checkpoint)
  }
  function clock({ key, deadline, signal }: Round) {
    return { key, deadline, closed: resources.isClosed, aborted: signal?.aborted, now: now() }
  }
  return { tasks, entries, now, apply, create, clock, resources, store, queue,
    stamp() { apply('stamp', new Date(platform.wallNow()).toISOString()) } }
}

async function runCheckpoints(host: Worker, round: Round, batches: BatchCheckpointReport[]) {
  const { key, deadline, signal, yieldBefore } = round
  const { apply, tasks, entries, now } = host
  const order = apply<number[]>('order', { key })
  const defer = (index: number) => apply<boolean>('defer', { key, index, now: now() })
  try {
    for (const task of order) {
      if (yieldBefore && apply('yield', { key, yield: yieldBefore(), now: now() })) break
      const checkpoint = tasks.get(task)!
      const report = await checkpoint.run(deadline, signal, yieldBefore && defer)
      batches.push(report)
      const outcome = apply<Settlement>('settle', { key, task, report, now: now() })
      if (outcome.stamp) host.stamp()
      outcome.settled.forEach(id => entries.delete(id))
      if (outcome.retire) tasks.delete(task)
    }
  } finally { apply('pause', { key, now: now(), remaining: batches.length < order.length }) }
}

async function flushQueue(host: Worker, round: Round) {
  const { apply, clock, store } = host
  const batches: BatchCheckpointReport[] = []
  try {
    const plan = apply<Plan>('begin', { ...clock(round), envelope: store.batchEnvelopeBytes })
    if (plan.batches) {
      plan.batches.forEach(host.create)
      await runCheckpoints(host, round, batches)
    }
    const { info, step } = apply<Report>('report', { ...clock(round), forced: plan.forced })
    return { report: Object.freeze({ ...info, batches: Object.freeze(batches) }), step }
  } finally { apply('release', { key: round.key }) }
}

function schedules(host: Worker, hooks: QueueHooks, timeout: number) {
  const { resources, tasks, apply, store, now, queue } = host
  let waiting = 0
  let tail = Promise.resolve()
  const ignore = () => undefined
  function enqueue<T>(work: () => Promise<T>) {
    const run = tail.then(work)
    tail = run.then(ignore, ignore)
    return run
  }
  const clock = drainClock(now)
  const drain = new hooks.BackgroundDrain<number>({
    canDrain() {
      const closed = resources.isClosed
      return !closed && backlog.has(queue) || apply<boolean>('canDrain', { closed })
    },
    hasBacklog(force) {
      const prior = force ? undefined : backlog.get(queue)
      return prior ?? apply<boolean>('backlog', { force, now: clock.current() })
    },
    stepTargets: () => apply<number | null>('step', { now: now() }) ?? undefined,
    resumeAt() {
      return backlog.has(queue) ? undefined : apply<number | null>('wake', { now: clock.current() }) ?? undefined
    },
    foregroundWaiting: () => waiting > 0,
    enqueue,
    async flush(key, yieldBefore) {
      const result = await flushQueue(host, { key, deadline: now() + timeout, yieldBefore })
      return result.step
    },
  }, clock.sample)
  function submit(key: number, deadline: number, signal?: AbortSignal) {
    waiting++
    return enqueue(() => {
      waiting--
      return flushQueue(host, { key, deadline, signal }).then(outcome => outcome.report)
    })
  }
  return {
    requestDrain: (request?: BackgroundDrainRequest) => drain.request(request),
    flush: (deadline: number, signal?: AbortSignal) => submit(apply('issue'), deadline, signal),
    checkpointRun: (run: string, through: number | undefined, deadline: number, signal?: AbortSignal) =>
      submit(apply('issue', { run, through }), deadline, signal),
    health: () => Object.freeze(apply<DeliverySchedulerHealth>('health')),
    stopAdmission: () => store.seal(),
    seal() {
      if (!apply('seal')) return
      drain.stop()
      store.seal()
      for (const task of tasks.values()) task.seal()
    },
  } satisfies DeliveryQueueScheduler
}

export function bindQueue(owner: DeliveryQueueScheduler, store: DeliveryQueueStore,
  resource: RuntimeObservationResource, registrations: readonly RuntimeObservationExporterRegistration[],
  runtime: RuntimeResources | DeliverySchedulerRuntime, hooks: QueueHooks) {
  const config = runtime instanceof hooks.RuntimeResources ? { resources: runtime } : runtime
  const worker = checkpoints(store, resource, registrations, config.resources, hooks)
  install(owner, schedules(worker, hooks, config.drainTimeoutMs ?? hooks.timeoutMs))
}

type StoreItem = DeliveryQueueEntry['item']
type Stage = { retained: boolean; entry: DeliveryQueueEntry }
export function bindStore(owner: DeliveryQueueStore, resource: RuntimeObservationResource,
  staging: DeliveryStaging, options: DeliveryQueueOptions, hooks: DeliveryQueueStoreHooks,
  terminalBytes: (item: RunTerminalRecord) => number) {
  const entries = new Map<number, DeliveryQueueEntry>()
  const ordinals = new WeakMap<DeliveryQueueEntry, number>()
  const queue = createQueue(owner, options, hooks, DeliveryDataError)
  let envelope: number | undefined
  const apply: Apply = (op, value = null) => parse(queue.apply(op, stringify(value)))
  const bytes = () => envelope ??= deliveryBatchEnvelopeBytes(resource)
  function evict(id: number) {
    const entry = entries.get(id)
    entries.delete(id)
    if (entry) try { hooks.onEvict?.(entry) } catch { /* Eviction is already final. */ }
  }
  stores.set(owner, { queue, entries, evict })
  function admit(kind: DeliveryQueueEntry['kind'], input: StoreItem) {
    let item: StoreItem = input, row: DeliveryQueueEntry | undefined
    function prepare() {
      if (kind === 'run-record') {
        const record = input as RunTerminalRecord
        return { kind, id: record.runId, runId: record.runId, priority: 'critical',
          bytes: terminalBytes(record), envelope: bytes() }
      }
      item = prepareDeliveryEvent(input as ObservationEvent, resource, owner.content)
      return { kind, id: item.eventId, runId: item.correlation.runId, sequence: item.sequence,
        priority: item.priority, bytes: preparedEventBytes(item), envelope: bytes() }
    }
    const result = compositionPolicy<QueueAdmission>('queueAdmit', kind, (op, arg) => {
      if (op === 'prepare') return prepare()
      if (op === 'eviction') return evict(arg as number)
      if (op !== 'stage') return apply(op, arg)
      const { retained, entry } = arg as Stage
      row = Object.freeze({ ...entry, item })
      if (retained) { entries.set(entry.ordinal, row); ordinals.set(row, entry.ordinal) }
      staging.stage(item)
      return undefined
    })
    if (!result.entry) return Object.freeze(result)
    const entry = row ?? entries.get(result.entry.ordinal) ?? Object.freeze({ ...result.entry, item })
    return Object.freeze({ ...result, entry })
  }
  installStore({ owner, entries, ordinals, staging }, { apply, bytes, admit })
}
