import type { EngineSession } from './run-ports.ts'
import type { CaptureReceipt, CorrelationContext, ObservationEvent, ObservationRunScope,
  ObservationPort, OpenObservationSpanInput } from '../../observation/index.ts'
import type { Observability, ObservationExporterRegistration as Registration,
  ObservationProcessor, FlushResult } from '../../observability/types.ts'
import type { BusOptions } from '../../observability/bus-types.ts'
import { observationPacket } from './plain.ts'
import { deepFreeze } from '../../primitives/freeze.ts'
import { BackgroundDrain } from '../../primitives/background-drain.ts'
import { callSyncEffect, createObservationQueue, drainClock } from './leaf.ts'
import { callRustHost } from './callback.ts'
import { createRustHost } from './host.ts'
import { runRustTask, flushRecords, closeExporters } from './executor.ts'
import { getRustRuntime, type RustRuntime } from '../rust-runtime/index.ts'

export function requireObservationRuntime(): RustRuntime {
  const runtime = getRustRuntime()
  if (typeof runtime?.observationPolicy !== 'function') {
    throw new Error('@alvin0/ai-agent-sdk-core requires a Rust runtime for observation')
  }
  return runtime
}

export function observationPolicy<T, Payload = unknown>(
  operation: string,
  input: unknown,
  dispatch?: (kind: string, input: Payload) => unknown,
  rehydrate?: (type: string, message: string) => Error | undefined,
): T {
  return callSyncEffect(requireObservationRuntime().observationPolicy, operation, input, dispatch,
    error => rehydrate?.(error.type!, error.message))
}

/** Borrow host values for a synchronous effect without copying callbacks or their results. */
export function observationEffect<T>(kind: string, callback: () => T): T {
  let result!: T
  observationPolicy(kind, null, () => {
    result = callback()
    return null
  })
  return result
}

export async function observationAsyncEffect<T>(
  kind: string, callback: () => T | Promise<T>,
): Promise<T> {
  requireObservationRuntime()
  return callRustHost(kind, callback)
}

export function observationTask<T>(
  kind: string, input: unknown, signal: AbortSignal, callback?: () => unknown,
): Promise<T> {
  const host = createRustHost(callback === undefined ? {} : { callbacks: new Map([[kind, callback]]) })
  const task = requireObservationRuntime().observationTask(kind, JSON.stringify(input))
  return runRustTask(task, host, { signal }) as Promise<T>
}

export function observationTimestamp(): string {
  return observationEffect('wallTimestamp', () => new Date().toISOString())
}

interface Receiver {
  take(engine: EngineSession, id: string, checkpoint: boolean): CaptureReceipt | Promise<CaptureReceipt>
  send(fields: ObservationFields): CaptureReceipt | undefined
  checkpointFields(fields: ObservationFields, signal?: AbortSignal): Promise<CaptureReceipt>
}
type Methods = { capture: ObservationPort['capture']; checkpoint: ObservationPort['checkpoint'] }
const receivers = new WeakMap<object, Receiver & Methods>()
export function registerRecordReceiver(port: ObservationPort, handlers: Receiver) {
  receivers.set(port, { capture: port.capture, checkpoint: port.checkpoint, ...handlers })
}

export function recordReceiver(port: ObservationPort) {
  const receiver = receivers.get(port)
  if (!receiver || Object.getOwnPropertyDescriptor(port, 'capture')?.value !== receiver.capture) return
  return Object.getOwnPropertyDescriptor(port, 'checkpoint')?.value === receiver.checkpoint ? receiver : undefined
}

export type ObservationFields = [string, number, string, string, string, number, unknown, unknown, unknown]

export function hostEvent(fields: ObservationFields): ObservationEvent {
  const [eventId, sequence, name, phase, occurredAt, monotonicMs, resource, correlation, data] = fields
  return deepFreeze({ schemaVersion: 1, eventId, sequence, name, phase, occurredAt, monotonicMs,
    priority: 'critical', resource, correlation, data } as ObservationEvent)
}

export function captureObservation(port: ObservationPort, fields: ObservationFields) {
  return recordReceiver(port)?.send(fields) ?? port.capture(hostEvent(fields))
}

export function checkpointObservation(port: ObservationPort, fields: ObservationFields, ...signals: [AbortSignal?]) {
  return recordReceiver(port)?.checkpointFields(fields, ...signals) ?? port.checkpoint!(hostEvent(fields), ...signals)
}

type Hooks = typeof import('../../observability/bus-helpers.ts') & typeof import('../../observability/privacy.ts')
  & typeof import('../../observation/index.ts') & typeof import('../../observability/logger.ts')
  & { now(): number; observationTimestamp(): string; deepFreeze: typeof deepFreeze }
interface BusConfig extends Pick<Observability, 'mode' | 'resource'> {
  options: BusOptions
  processors: readonly ObservationProcessor[]
  registrations: readonly Registration[]
  scope: ObservationRunScope
  correlation: CorrelationContext
}
interface Admission {
  receipt: CaptureReceipt
  register?: boolean; key?: number; retired?: number[]
  notify?: boolean; drain?: boolean
  inspect?: ObservationEvent; protected?: boolean
}
type Command = <T>(operation: string, input?: unknown) => T
type FailureKind = 'processor' | 'exporter' | 'span' | 'timeout'
type Failure = (kind: FailureKind, cause: unknown, message: string, row?: Registration, key?: string) => void

const { parse, stringify } = JSON

function queuePort(config: BusConfig, hSerializer: () => boolean) {
  const queue = createObservationQueue(config.options)
  function command<T>(op: string, input: unknown = null): T {
    const reply = parse(queue.apply('bus.' + op, stringify(input))) as { Ok: T; Err?: { message: string } }
    if (reply.Err) throw new TypeError(reply.Err.message)
    return reply.Ok
  }
  const resident = command<boolean>('configure', {
    content: config.options.content, processors: config.processors.length, redactors: config.options.redactors?.length,
  })
  function capturePacket(event: ObservationEvent, ids: boolean) {
    const packet = resident && hSerializer() && observationPacket({ event, ids })
    if (!packet) return
    const result = parse(queue.apply('bus.capture', packet)) as { Ok?: Admission }
    return result.Ok?.inspect ? undefined : result.Ok
  }
  return { queue, command, resident, capturePacket }
}

function prepared(config: BusConfig, h: Hooks, source: ObservationEvent, protectedRecord: boolean) {
  const { processors, options } = config
  const privacy = { ...options, redactors: options.redactors! }
  let current: ObservationEvent, next: ObservationEvent | undefined, processor: ObservationProcessor
  observationPolicy<void, number>('busApplyProcessors',
    { protected: protectedRecord, processors: processors.length }, (op, index) => {
      switch (op) {
        case 'sanitize': current = h.sanitizeObservationEvent(source, privacy); return
        case 'transform':
          processor = processors[index]!
          next = processor.transform(current)
          return next !== undefined
        case 'sanitizeReplacement': {
          const value = h.sanitizeObservationEvent(next, privacy)
          const same = h.sameEnvelope(current, value)
          current = value
          return same
        }
        case 'id': return processor.id
        default: return undefined
      }
    })
  return current!
}

function spanOpener(config: BusConfig, h: Hooks, failure: Failure) {
  const open = config.options.openSpan
  return (input: OpenObservationSpanInput) => {
    if (open === undefined) return h.createCoreSpan(input)
    try {
      const span = h.snapshotObservationSpan(open(input))
      if (span !== undefined) return span
      failure('span', new TypeError('invalid span'), 'observation span backend returned an invalid span')
    } catch (error) { failure('span', error, 'observation span backend failed') }
    return h.createCoreSpan(input)
  }
}

function observeFailure(config: BusConfig, h: Hooks, host: {
  command: Command; notify(): void; publish(packet: object): void
}): Failure {
  return (kind, cause, message, row, key) => {
    const error = h.safeFailure(cause, message)
    host.command('failure', { kind, error, requirement: row?.requirement })
    host.notify()
    if (!key) return
    host.notify()
    if (!host.command('reserveFailure', key)) return
    try {
      host.publish({ key, error, id: h.createOperationId(), sequence: config.scope.nextSequence(),
        at: observationTimestamp(), clock: config.scope.monotonicMs(), resource: config.resource,
        correlation: config.correlation })
    } catch { /* Failure reporting is isolated. */ }
  }
}

export interface BusHost {
  h: Hooks; config: BusConfig; command: Command
  visible: Map<number, ObservationEvent>
  retire(keys: number[]): void
  notify(): void; failure: Failure
}

function stage(host: BusHost, key: number, receipt: CaptureReceipt) {
  const { config, visible, command } = host
  for (const row of config.registrations) {
    const invoke = row.exporter.stage
    if (invoke === undefined) continue
    let event = visible.get(key)
    if (!event) {
      event = command<ObservationEvent>('stage', key)
      Object.setPrototypeOf(event.correlation, null)
      visible.set(key, deepFreeze(event))
    }
    try {
      const pending = invoke.call(row.exporter, event)
      if (pending !== undefined) void Promise.resolve(pending).catch(() => undefined)
    } catch (cause) {
      host.failure('exporter', cause, 'observation exporter failed', row)
      const reply = command<{ retire: boolean; receipt?: CaptureReceipt }>('stageFailure', {
        key, id: row.exporter.id, requirement: row.requirement, eventId: event.eventId, priority: event.priority,
      })
      if (reply.retire) visible.delete(key)
      if (reply.receipt) { host.notify(); return reply.receipt }
    }
  }
  return receipt
}

export function bindBus(config: BusConfig, h: Hooks): Observability {
  const { mode, resource, options, registrations } = config
  const { queue, command, resident, capturePacket } = queuePort(config, h.usesDefaultEventSerializer)
  const visible = new Map<number, ObservationEvent>()
  const ids = registrations.length > 0
  const health = () => h.deepFreeze(command<ReturnType<Observability['health']>>('health'))
  const notify = () => {
    const callback = options.onHealthChange
    try { callback?.(health()) } catch { /* Health listeners cannot prevent admission. */ }
  }
  const failure = observeFailure(config, h, {
    command, notify, publish: data => finish(command('publishFailure', { ...data, ids,
      direct: resident && h.usesDefaultEventSerializer() })),
  })
  const retire = (keys: number[]) => { for (const id of keys) visible.delete(id) }
  const host = { config, h, visible, command, retire, notify, failure }
  const delivery = busDelivery(host)
  const { finish, capture } = captures(host, delivery, ids, capturePacket)
  const api: Observability = {
    mode, resource, capture, health, openSpan: spanOpener(config, h, failure),
    async checkpoint(event, signal) { return delivery.checkpoint(capture(event), signal) },
    logger: context => h.createBusLogger({ minimumLevel: options.minimumLogLevel, resource, emit: capture }, context),
    flush: delivery.flush, shutdown: delivery.shutdown,
  }
  if (resident && h.usesDefaultEventSerializer()) registerRecordReceiver(api, {
    take(engine, id, checkpoint) {
      const result = parse(engine.captureBus(queue, stringify({ id, ids }))) as Admission
      const receipt = finish(result)
      return checkpoint ? delivery.checkpoint(receipt) : receipt
    },
    send: event => finish(command('capture', { event, ids })),
    checkpointFields: (event, signal) => delivery.checkpoint(finish(command('capture', { event, ids })), signal),
  })
  return api
}

function captures(host: BusHost, delivery: ReturnType<typeof busDelivery>, ids: boolean,
  capturePacket: ReturnType<typeof queuePort>['capturePacket']) {
  const { h, config, visible, retire, notify, command, failure } = host
  function register(result: Admission) {
    if (!result.register) return result
    retire(result.retired ?? [])
    let names
    try { names = config.registrations.map(row => row.exporter.id) }
    catch (error) { command('register'); throw error }
    return command<Admission>('register', names)
  }
  function finish(input: Admission, exposed?: ObservationEvent): CaptureReceipt {
    const result = register(input)
    if (result.inspect) return admit(result.inspect, !!result.protected)
    const { key, receipt, retired } = result
    if (retired) retire(retired)
    if (key !== undefined && exposed) visible.set(key, exposed)
    if (result.notify) notify()
    const taken = key === undefined ? receipt : stage(host, key, receipt)
    if (result.drain) delivery.request()
    return Object.freeze(taken)
  }
  function admit(raw: ObservationEvent, protectedRecord: boolean) {
    const event = prepared(config, h, raw, protectedRecord)
    return finish(command<Admission>('prepared', {
      event, protected: protectedRecord, bytes: h.serializedEventBytes(event), ids,
    }), event)
  }
  function capture(event: ObservationEvent): CaptureReceipt {
    const id = h.eventIdOf(event)
    if (!delivery.closing()) {
      try {
        const result = capturePacket(event, ids)
        return result ? finish(result) : admit(event, false)
      } catch (error) { failure('processor', error, 'observation processor failed', undefined, 'processor:capture') }
    }
    return Object.freeze(command<CaptureReceipt>('rejected', { id }))
  }
  return { capture, finish }
}

function busDelivery(host: BusHost) {
  const { config: { registrations, options, mode }, h, command } = host
  let tail: Promise<unknown> = Promise.resolve(), foreground = 0
  let shutdown: Promise<FlushResult> | undefined
  const exporters = () => registrations.map(({ exporter, requirement }) => ({ id: exporter.id, requirement }))
  const clock = drainClock(h.now)
  const drain = new BackgroundDrain<string[]>({
    canDrain: () => !shutdown && !!registrations.length,
    hasBacklog: force => command('backlog', { exporters: exporters(), now: clock.current(), force }),
    stepTargets: () => command<string[] | null>('step', { exporters: exporters(), now: h.now() }) ?? undefined,
    flush: (targets, yieldBefore) => flushRecords(host, {
      targets, timeout: options.flushTimeoutMs, yieldBefore,
    }).then(outcome => outcome.step),
    foregroundWaiting: () => foreground > 0,
    enqueue(task) { tail = tail.then(task, task) },
    resumeAt: () => command<number | null>('wake', {
      ids: registrations.map(row => row.exporter.id), now: clock.current(),
    }) ?? undefined,
  }, clock.sample)
  function schedule(targets: string[], timeout: number, external?: AbortSignal) {
    foreground++
    function task() {
      foreground--
      return flushRecords(host, { targets, timeout, external })
    }
    const result = tail.then(task, task)
    tail = result
    return result
  }
  async function checkpoint(receipt: CaptureReceipt, signal?: AbortSignal) {
    const action = command<{ receipt?: CaptureReceipt; targets: string[] }>('checkpoint', { mode, receipt })
    if (action.receipt) return Object.freeze(action.receipt)
    const result = await schedule(action.targets, options.flushTimeoutMs, signal)
    const boundary = result.requiredComplete ? h.requiredBoundary(registrations) : null
    return Object.freeze(command<Admission>('checkpoint', { mode, receipt, boundary }).receipt)
  }
  function flush(signal?: AbortSignal) {
    if (shutdown) throw new TypeError('observability is closed')
    return schedule(command('ids'), options.flushTimeoutMs, signal).then(h.publicFlushResult)
  }
  async function close(external?: AbortSignal) {
    drain.stop()
    const targets = command<string[]>('closing')
    const deadline = h.deadlineSignal(options.shutdownTimeoutMs, external)
    try {
      const delivery = () => schedule(targets, options.shutdownTimeoutMs, deadline.signal).then(h.publicFlushResult)
      return Object.freeze(await closeExporters(host, deadline.signal, delivery))
    } finally {
      deadline.clear()
      command('closed')
      host.visible.clear()
      host.notify()
    }
  }
  return { request: () => drain.request(), checkpoint, flush, closing: () => !!shutdown,
    shutdown: (signal?: AbortSignal) => shutdown ??= close(signal) }
}
