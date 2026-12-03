import { getRustRuntime, type RustRuntime } from './index.ts'

type RowStatus = keyof typeof statuses

export const EXPORTER_ACTION = Object.freeze({ eligible: 1, shed: 2 })
export const RETRY_ACTION = Object.freeze({ none: 0, due: 1, inspectExporters: 2 })
export const SETTLEMENT_ACTION = Object.freeze({
  resetBackoff: 1, rememberFailure: 2, recordFailure: 4, settleFailed: 8, settleIfPressured: 16, inspectDeferred: 32,
})

export interface DeliverySchedulerPolicy {
  exporter(paused: boolean, bestEffort: boolean, down: boolean, pressured: boolean): number
  retry(retainedTasks: boolean, moreRetained: boolean): number
  settlement(status: RowStatus, bestEffort: boolean, background: boolean, tentative: boolean): number
}

const RETRY_OFFSET = 16
const SETTLEMENT_OFFSET = RETRY_OFFSET + 4
const SETTLEMENT_WIDTH = 8
const TABLE_LENGTH = SETTLEMENT_OFFSET + 7 * SETTLEMENT_WIDTH
const statuses = Object.freeze({
  complete: 0, partial: 1, failed: 2, 'timed-out': 3, aborted: 4, closed: 5, deferred: 6,
})

const installed = new WeakMap<RustRuntime, DeliverySchedulerPolicy>()

/** Fetch the Rust policy once. A queue can inspect many retained entries, each with several exporters. */
export function deliverySchedulerPolicy(): DeliverySchedulerPolicy {
  const runtime = getRustRuntime()
  if (runtime?.deliverySchedulerPolicies === undefined) return typescriptPolicy
  const existing = installed.get(runtime)
  if (existing !== undefined) return existing
  const policy = bindTable(runtime.deliverySchedulerPolicies())
  installed.set(runtime, policy)
  return policy
}

function bindTable(table: Uint8Array): DeliverySchedulerPolicy {
  if (table.length !== TABLE_LENGTH) throw new Error('Invalid delivery scheduler policy table')
  return {
    exporter: (paused, bestEffort, down, pressured) => table[bits(paused, bestEffort, down, pressured)]!,
    retry: (retainedTasks, moreRetained) => table[RETRY_OFFSET + bits(retainedTasks, moreRetained)]!,
    settlement(status, bestEffort, background, tentative) {
      const offset = SETTLEMENT_OFFSET + statuses[status] * SETTLEMENT_WIDTH
      return table[offset + bits(bestEffort, background, tentative)]!
    },
  }
}

function bits(first: boolean, second: boolean, third = false, fourth = false): number {
  return Number(first) | (Number(second) << 1) | (Number(third) << 2) | (Number(fourth) << 3)
}

const typescriptPolicy: DeliverySchedulerPolicy = {
  exporter(paused, bestEffort, down, pressured) {
    const shed = bestEffort && down && pressured
    return (shed ? EXPORTER_ACTION.shed : 0) | (!paused || shed ? EXPORTER_ACTION.eligible : 0)
  },
  retry(retainedTasks, moreRetained) {
    if (!retainedTasks) return RETRY_ACTION.none
    return moreRetained ? RETRY_ACTION.due : RETRY_ACTION.inspectExporters
  },
  settlement(status, bestEffort, background, tentative) {
    if (status === 'complete' || status === 'partial') return SETTLEMENT_ACTION.resetBackoff
    if (status === 'deferred') return SETTLEMENT_ACTION.inspectDeferred
    if (status === 'failed' || status === 'timed-out') return failureActions(bestEffort, background, tentative)
    return bestEffort && !background ? SETTLEMENT_ACTION.settleFailed : 0
  },
}

function failureActions(bestEffort: boolean, background: boolean, tentative: boolean): number {
  const { rememberFailure, recordFailure, settleIfPressured, settleFailed } = SETTLEMENT_ACTION
  if (background && tentative) return rememberFailure
  const recorded = rememberFailure | recordFailure
  if (!bestEffort) return recorded
  return recorded | (background ? settleIfPressured : settleFailed)
}
