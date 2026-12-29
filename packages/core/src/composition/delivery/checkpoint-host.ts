import { compositionPolicy, compositionTask, requireCompositionRuntime } from '../../internal/rust-host/composition.ts'
import type { CancellationScope, RuntimeResources } from '../../platform/resources.ts'
import { deepFreeze } from '../../primitives/freeze.ts'
import { arrayData } from '../common/data.ts'
import type { ObservationDeliveryBatch } from '../exporter/delivery-types.ts'
import type { RuntimeObservationExporterRegistration as Registration } from '../exporter/types.ts'
import { atDeadline, BoundaryFailure } from '../lifecycle/bounded.ts'
import { validateDeliveryAck } from './ack.ts'
import type { DeliveryAttemptReport } from './attempt.ts'
import { isPreparedBatch } from './batch.ts'
import type { BatchCheckpointReport, DeliveryCheckpoint } from './checkpoint.ts'
import { DeliveryDataError } from './data.ts'

const { parse, stringify } = JSON
type Apply = (op: string, input: unknown) => DeliveryAttemptReport
type Attempt = ReturnType<typeof bindAttempt>

function openAttempt(batch: ObservationDeliveryBatch, row: Registration, resources: RuntimeResources) {
  if (!isPreparedBatch(batch) || !row.exporter.supportedBoundaries.includes(row.boundary)) throw new DeliveryDataError()
  const boundary = row.boundary
  const exporter = row.exporter
  const send = exporter.export
  if (typeof send !== 'function') throw new TypeError('Required capability method is absent')
  const abort = resources.platform.controller()
  const policy = new (requireCompositionRuntime().CompositionAttempt)(stringify({
    boundary, events: batch.events.map(item => item.eventId), runs: batch.runRecords.map(item => item.runId),
  }))
  const apply: Apply = (op, input) => parse(policy.apply(op, stringify(input)))
  function seal() {
    if (apply('seal', null)) abort.abort(new Error('Observation delivery is closed'))
  }
  const current = () => deepFreeze(apply('current', resources.isClosed))
  const transmit = (signal: AbortSignal) => Reflect.apply(send, exporter, [batch, signal])
  return { abort, apply, seal, current, transmit }
}

function elapsed(resources: RuntimeResources, deadline: number) {
  const now = resources.platform.monotonicNow()
  return compositionPolicy<{ cancel: boolean }>('boundedDeadline', ['sample', String(deadline), String(now)]).cancel
}

export function bindAttempt(batch: ObservationDeliveryBatch, row: Registration, resources: RuntimeResources) {
  const { apply, abort, seal, current, transmit } = openAttempt(batch, row, resources)
  let pending: Promise<DeliveryAttemptReport> | undefined
  function report(outcome: string, fields?: object) {
    return deepFreeze(apply('settle', { outcome, closed: resources.isClosed, ...fields }))
  }
  async function run(deadline: number, caller?: AbortSignal) {
    let cancellation: CancellationScope | undefined
    let failure = 'failed'
    try {
      const signals = caller === undefined ? [abort.signal] : [abort.signal, caller]
      cancellation = resources.cancellation(signals)
      const value = await atDeadline(resources, deadline, transmit, { caller: cancellation.signal })
      const prior = apply('current', resources.isClosed)
      if (prior.status === 'closed') return deepFreeze(prior)
      failure = 'invalid'
      const ack = validateDeliveryAck(value, batch)
      const late = elapsed(resources, deadline)
      if (late) cancellation.cancel()
      return report('ack', { late, aborted: cancellation.signal.aborted,
        events: ack.acceptedEventIds, runs: ack.acceptedRunIds })
    } catch (error) {
      return report(error instanceof BoundaryFailure ? error.reason : failure)
    } finally { cancellation?.dispose() }
  }
  function send(deadline: number, caller?: AbortSignal) {
    if (pending) return pending
    const ready = apply('send', resources.isClosed)
    if (ready) return Promise.resolve(deepFreeze(ready))
    pending = run(deadline, caller).finally(() => { pending = undefined })
    return pending
  }
  return { current, seal, send }
}

function capture(batch: ObservationDeliveryBatch, source: readonly Registration[], resources: RuntimeResources) {
  let registrations: Registration[] = []
  const attempts: Attempt[] = []
  try {
    compositionPolicy<number>('checkpointValidate', isPreparedBatch(batch), (op, arg) => {
      const index = arg as number
      if (op === 'length') {
        registrations = arrayData(source, index) as Registration[]
        return registrations.length
      }
      const row = registrations[index]!
      if (op === 'id') return row.exporter.id
      attempts.push(bindAttempt(batch, row, resources))
      return undefined
    })
    return { registrations, attempts }
  } catch { throw new DeliveryDataError() }
}

function metadata(row: Registration) { return [row.requirement, row.boundary] }

export function bindCheckpoint(batch: ObservationDeliveryBatch, source: readonly Registration[],
  resources: RuntimeResources): Pick<DeliveryCheckpoint, 'seal' | 'run'> {
  const lease = new (requireCompositionRuntime().RuntimeLeaseState)()
  const { registrations, attempts } = capture(batch, source, resources)
  let pending: Promise<BatchCheckpointReport> | undefined
  function seal() {
    if (lease.seal()) for (const entry of attempts) entry.seal()
  }
  function run(deadline: number, caller?: AbortSignal, defer?: (index: number) => boolean) {
    if (pending) return pending
    if (!lease.isOpen()) {
      const closed = compositionPolicy<BatchCheckpointReport>('checkpointClosed', registrations.map(metadata))
      return Promise.resolve(deepFreeze(closed))
    }
    async function execute(input: unknown) {
      const [operation, index] = input as [string, number]
      if (operation === 'sealed') return !lease.isOpen()
      const attempt = attempts[index]!
      const result = defer?.(index) === true ? attempt.current() : await attempt.send(deadline, caller)
      return [metadata(registrations[index]!), result]
    }
    const work = compositionTask<BatchCheckpointReport>('deliveryCheckpoint', attempts.length, 'checkpoint', execute)
    pending = work.then(deepFreeze).finally(() => { pending = undefined })
    return pending
  }
  return { run, seal }
}
