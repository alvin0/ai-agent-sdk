import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import type { CaptureReceipt, DeliveryMode } from '../../observation/index.ts'
import type { QueueAdmission } from '../queue/types.ts'
import type { DeliveryQueueScheduler, QueueFlushReport } from '../queue/scheduler.ts'
import type { TerminalCheckpointResult } from './port.ts'

type EventReceipt = Omit<CaptureReceipt, 'eventId'>
type TerminalReceipt = Omit<TerminalCheckpointResult, 'runId' | 'delivery'>
type Plan<T> = { drain: 'force' | 'request' | 'none'; receipt: T | null }
type Driver = { scheduler: DeliveryQueueScheduler; deadline(): number; isSealed(): boolean }

function plan<T>(terminal: boolean, mode: DeliveryMode, admission: QueueAdmission): Plan<T> {
  return compositionPolicy('observationCheckpoint', {
    terminal, operational: mode === 'operational', status: admission.status,
    reason: admission.reason, hasEntry: admission.entry !== undefined,
  })
}

function result<T>(terminal: boolean, delivery: QueueFlushReport, host: Driver): T {
  const requiredComplete = delivery.requiredComplete
  const reached = requiredComplete ? delivery.reachedBoundary : 'none'
  return compositionPolicy('observationDelivered', { terminal, requiredComplete, reached, sealed: host.isSealed() })
}

function drain(scheduler: DeliveryQueueScheduler, action: Plan<unknown>['drain']) {
  if (action === 'force') scheduler.requestDrain({ force: true })
  if (action === 'request') scheduler.requestDrain()
}

export function captured(eventId: string, admission: QueueAdmission): CaptureReceipt {
  const outcome = plan<EventReceipt>(false, 'operational', admission)
  return Object.freeze({ eventId, ...outcome.receipt! })
}

export function checkpoints(host: Driver) {
  const { scheduler } = host
  async function event(input: { eventId: string }, mode: () => DeliveryMode,
    admit: () => QueueAdmission, signal?: AbortSignal) {
    const admission = admit()
    const eventId = input.eventId
    const action = plan<EventReceipt>(false, mode(), admission)
    if (action.receipt) {
      drain(scheduler, action.drain)
      const id = action.drain === 'none' ? input.eventId : eventId
      return Object.freeze({ eventId: id, ...action.receipt })
    }
    const entry = admission.entry!
    const pending = scheduler.checkpointRun(entry.runId, entry.sequence, host.deadline(), signal)
    drain(scheduler, action.drain)
    const checked = result<EventReceipt>(false, await pending, host)
    return Object.freeze({ eventId: input.eventId, ...checked })
  }

  async function terminal(input: { runId: string }, mode: () => DeliveryMode,
    admit: () => QueueAdmission, signal?: AbortSignal) {
    const admission = admit()
    const action = plan<TerminalReceipt>(true, mode(), admission)
    if (action.receipt) {
      drain(scheduler, action.drain)
      return Object.freeze({ runId: input.runId, ...action.receipt })
    }
    const pending = scheduler.checkpointRun(input.runId, undefined, host.deadline(), signal)
    drain(scheduler, action.drain)
    const delivery = await pending
    const checked = result<TerminalReceipt>(true, delivery, host)
    return Object.freeze({ runId: input.runId, ...checked, delivery })
  }
  return { event, terminal }
}
