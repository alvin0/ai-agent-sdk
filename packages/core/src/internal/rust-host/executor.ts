import type { ObservationBatch, ObservationExporterRegistration as Registration } from '../../observability/types.ts'
import type { FlushOutcome } from '../../observability/bus-types.ts'
import type { BusHost } from './observation.ts'
import { getRustRuntime, type RustTask } from '../rust-runtime/index.ts'
import { RedirectError, type RustHost } from './host.ts'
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

type Pacing = { paused: boolean; down: boolean; tentative: boolean }
type FailurePlan = { record: boolean; settle: boolean; whenPressured: boolean }
type Attempt = { row: Registration; keys: number[]; name: string }

type Delivery = {
  paused(row: Registration, name: string): boolean
  aborted(): boolean
  send(attempt: Attempt): Promise<boolean>
}

async function deliver(host: BusHost, work: Flush, { paused, aborted, send }: Delivery) {
  for (const row of host.config.registrations) {
    const name = row.exporter.id
    if (paused(row, name)) continue
    for (;;) {
      const keys = host.command<number[]>('select', [work.targets, row.exporter.id])
      if (!keys.length) break
      if (work.yieldBefore?.() === true) return
      if (aborted() || !await send({ row, keys, name })) break
    }
  }
}

function exporterCalls(host: BusHost, work: Flush, signal: AbortSignal) {
  const { command, h } = host
  const failures = new Set<string>(), skipped: string[] = []
  const background = !!work.yieldBefore
  let progressed = false, timedOut = false
  const pacing = (row: Registration) => command<Pacing>('pacing', { id: row.exporter.id, now: h.now() })
  function paused(row: Registration, name: string) {
    if (!background || !pacing(row).paused) return false
    skipped.push(name)
    if (row.requirement === 'best-effort' && pacing(row).down && command('pressure')) {
      host.retire(command('shed', { targets: work.targets, id: row.exporter.id }))
    }
    return true
  }
  function aborted() {
    if (!signal.aborted) return false
    if (h.isTimeoutAbort(signal)) timedOut = true
    return true
  }
  function fail({ name, row, keys }: Attempt, cause: unknown) {
    aborted()
    failures.add(name)
    const tentative = background && pacing(row).tentative
    const plan = command<FailurePlan>('failurePlan', { requirement: row.requirement, background, tentative })
    if (plan.record) host.failure('exporter', cause, 'observation exporter failed', row, 'exporter:' + row.exporter.id)
    if (plan.settle || (plan.whenPressured && command('pressure'))) {
      host.retire(command('settle', { keys, id: row.exporter.id }))
    }
    return false
  }
  async function send(attempt: Attempt) {
    const { row, keys, name } = attempt
    const batch = batchView(host, keys)
    let reply
    try { reply = await exportBatch(host, row, batch, signal) }
    catch (error) { return fail(attempt, error) }
    if (!command('accepted', { batch: batch.batchId, ...reply })) {
      return fail(attempt, new TypeError(`observation exporter ${name} returned an invalid acknowledgment`))
    }
    progressed = true
    host.retire(command('ack', { keys, id: row.exporter.id, at: h.observationTimestamp() }))
    host.notify()
    return true
  }
  async function run() {
    try { await deliver(host, work, { paused, aborted, send }) }
    finally {
      command('pause', { failures: Array.from(failures), now: h.now() })
      if (h.isTimeoutAbort(signal)) {
        timedOut = true
        if (!background) host.failure('timeout', signal.reason, 'observation flush timed out')
      }
    }
    return { failed: failures.size > 0, skipped, progressed, timedOut }
  }
  return run
}

export async function flushRecords(host: BusHost, work: Flush): Promise<FlushOutcome> {
  const { h, command, config: { registrations } } = host
  const before = command<number>('before')
  const deadline = h.deadlineSignal(work.timeout, work.external)
  try {
    const result = await exporterCalls(host, work, deadline.signal)()
    const required = registrations.filter(row => row.requirement === 'required').map(row => row.exporter.id)
    return h.deepFreeze(command('outcome', { ...result, before, required, targets: work.targets }))
  } finally { deadline.clear() }
}

export async function closeExporters<T>(host: BusHost, signal: AbortSignal, flush: () => Promise<T>) {
  const rows = host.config.registrations
  const result = await flush()
  const order = host.command<number[]>('shutdownOrder', rows.map(() => null))
  let failed = false
  for (const index of order) {
    const row = rows[index]!
    const close = row.exporter.shutdown?.bind(row.exporter, signal)
    if (!close) continue
    try { await host.h.raceAbort(Promise.resolve(close()), signal) }
    catch (error) {
      host.failure('exporter', error, 'observation exporter failed', row)
      failed = true
    }
  }
  return failed ? host.command<T>('shutdownFailure', result) : result
}
