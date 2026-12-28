import type { ObservationBatch, ObservationExporterRegistration as Registration } from '../../observability/types.ts'
import type { FlushOutcome } from '../../observability/bus-types.ts'
import type { RustErrorCallback } from './executor-types.ts'
import type { BusHost } from './observation.ts'
import { getRustRuntime, type RustTask } from '../rust-runtime/index.ts'
import { createRustHost, RedirectError, type RustHost } from './host.ts'
import type { RunRustTaskOptions } from './executor-types.ts'

export type { RunRustTaskOptions, RustErrorCallback } from './executor-types.ts'

export function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (error: unknown) => void
  const promise = new Promise<T>((done, fail) => {
    resolve = done
    reject = fail
  })
  return { promise, resolve, reject }
}

export function runRustTask(task: RustTask, host: RustHost, options: RunRustTaskOptions = {}): Promise<unknown> {
  const runtime = getRustRuntime()
  if (typeof runtime?.runJsRustTask !== 'function') {
    throw new Error('@alvin0/ai-agent-sdk-core requires the Rust runtime with JavaScript task execution')
  }
  const args: [RustTask, object, object, (error: unknown) => boolean] = [task, host, options, RedirectError.is]
  if (typeof task.runOwned === 'function') return task.runOwned(args)
  return runtime.runJsRustTask(args)
}

function observationWork<T>(operation: string, input: unknown, call: RustHost['call'],
  errorCallbacks: Map<string, RustErrorCallback>) {
  const task = getRustRuntime()!.observationTask(operation, JSON.stringify(input))
  return runRustTask(task, { ...createRustHost(), call }, { errorCallbacks }) as Promise<T>
}

type Flush = { targets: string[]; timeout: number; external?: AbortSignal | undefined; yieldBefore?: () => boolean }

function batchView(host: BusHost, keys: number[]) {
  const { command, h, visible } = host
  const id = h.createOperationId()
  const batch = command<ObservationBatch>('batch', { keys: keys.map(k => visible.has(k) ? null : k),
    id, at: h.observationTimestamp() })
  const events = batch.events.map((event, index) => {
    const key = keys[index]!
    const seen = visible.get(key)
    if (seen) return seen
    Object.setPrototypeOf(event.correlation, null)
    visible.set(key, event)
    return event
  })
  return h.deepFreeze({ ...batch, events })
}

async function exportBatch(host: BusHost, row: Registration, batch: ObservationBatch, signal: AbortSignal) {
  const pending = row.exporter.export(batch, signal)
  const ack = await host.h.raceAbort(Promise.resolve(pending), signal)
  const id = ack.batchId
  return id === batch.batchId ? { batchId: id, accepted: ack.accepted === true } : {}
}

function exporterCalls(host: BusHost, work: Flush, signal: AbortSignal) {
  const { command, h, config } = host
  let keys: number[], row: Registration, batch: ObservationBatch
  const id = () => row.exporter.id
  const pacing = () => command<{ paused: boolean; down: boolean; tentative: boolean }>('pacing',
    { id: id(), now: h.now() })
  function failure(payload: unknown, _: AbortSignal, resolve: (value: unknown) => unknown) {
    const detail = payload as { invalid: boolean; exporter: string; error: unknown }
    const cause = detail.invalid ? new TypeError(
      `observation exporter ${detail.exporter} returned an invalid acknowledgment`,
    ) : resolve(detail.error)
    host.failure('exporter', cause, 'observation exporter failed', row, 'exporter:' + id())
  }
  function control(op: string, input: unknown) {
    switch (op) {
      case 'selectExporter': row = config.registrations[input as number]!; return id()
      case 'paused': case 'down': case 'tentative': return pacing()[op]
      case 'bestEffort': return row.requirement === 'best-effort'
      case 'pressure': return command('pressure')
      case 'yield': return work.yieldBefore?.() === true
      case 'abortState': return abortState(host, signal)
      default: throw new TypeError('Unknown observation action')
    }
  }
  function call(op: string, input: unknown): unknown {
    switch (op) {
      case 'removeWithoutExporters': return
      case 'shed': return host.retire(command('shed', { targets: work.targets, id: id() }))
      case 'selectBatch': keys = command('select', [work.targets, id()]); return keys.length > 0
      case 'createBatch': batch = batchView(host, keys); return batch.batchId
      case 'export': return exportBatch(host, row, batch, signal)
      case 'acknowledge':
        host.retire(command('ack', { keys, id: id(), at: h.observationTimestamp() }))
        return host.notify()
      case 'settleFailed': return host.retire(command('settle', { keys, id: id() }))
      case 'endFlush': return endFlush(host, input as { failures: string[]; background: boolean }, signal)
      default: return control(op, input)
    }
  }
  return { call, failure }
}

function abortState(host: BusHost, signal: AbortSignal) {
  if (!signal.aborted) return null
  return host.h.isTimeoutAbort(signal) ? 'timeout' : 'aborted'
}

function endFlush(host: BusHost, input: { failures: string[]; background: boolean }, signal: AbortSignal) {
  host.command('pause', { failures: input.failures, now: host.h.now() })
  const timeout = host.h.isTimeoutAbort(signal)
  if (timeout && !input.background) host.failure('timeout', signal.reason, 'observation flush timed out')
  return timeout
}

export async function flushRecords(host: BusHost, work: Flush): Promise<FlushOutcome> {
  const { h, command, config: { registrations } } = host
  const before = command<number>('before')
  const deadline = h.deadlineSignal(work.timeout, work.external)
  try {
    const { call, failure } = exporterCalls(host, work, deadline.signal)
    const input = { registrations: registrations.length, background: !!work.yieldBefore }
    const errors = new Map<string, RustErrorCallback>([['recordFailure', failure]])
    const result = await observationWork<object>('flush', input, call, errors)
    const required = registrations.filter(row => row.requirement === 'required').map(row => row.exporter.id)
    return h.deepFreeze(command('outcome', { ...result, before, required, targets: work.targets }))
  } finally { deadline.clear() }
}

export function closeExporters<T>(host: BusHost, signal: AbortSignal, flush: () => Promise<T>) {
  const rows = host.config.registrations
  let row: Registration, close: (() => Promise<void>) | undefined
  const failure: RustErrorCallback = (error, _, resolve) =>
    host.failure('exporter', resolve(error), 'observation exporter failed', row)
  function call(name: string, input: unknown) {
    if (name === 'flush') return flush()
    if (name === 'selectShutdown') {
      row = rows[input as number]!
      close = row.exporter.shutdown?.bind(row.exporter, signal)
      return close !== undefined
    }
    return host.h.raceAbort(Promise.resolve(close!()), signal)
  }
  return observationWork<T>('shutdown', rows.length, call, new Map([['recordShutdownFailure', failure]]))
}
