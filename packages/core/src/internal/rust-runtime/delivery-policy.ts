import { getRustRuntime, type RustRuntime } from './index.ts'

type RowStatus = 'complete' | 'partial' | 'failed' | 'timed-out' | 'aborted' | 'closed' | 'deferred'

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

interface SchedulerTable {
  exporter: number[]
  retry: number[]
  settlement: Record<RowStatus, number[]>
}

const installed = new WeakMap<RustRuntime, DeliverySchedulerPolicy>()

/** Fetch the Rust policy once. A queue can inspect many retained entries, each with several exporters. */
export function deliverySchedulerPolicy(): DeliverySchedulerPolicy {
  const runtime = getRustRuntime()
  if (runtime?.deliverySchedulerPolicies === undefined) {
    throw new Error('The @alvin0/ai-agent-sdk-core package requires the Rust runtime for composition')
  }
  const existing = installed.get(runtime)
  if (existing !== undefined) return existing
  const policy = bindTable(runtime.deliverySchedulerPolicies())
  installed.set(runtime, policy)
  return policy
}

function bindTable(bytes: Uint8Array): DeliverySchedulerPolicy {
  const table = JSON.parse(new TextDecoder().decode(bytes)) as SchedulerTable
  return {
    exporter: (paused, bestEffort, down, pressured) => table.exporter[bits(paused, bestEffort, down, pressured)]!,
    retry: (retainedTasks, moreRetained) => table.retry[bits(retainedTasks, moreRetained)]!,
    settlement(status, bestEffort, background, tentative) {
      return table.settlement[status][bits(bestEffort, background, tentative)]!
    },
  }
}

function bits(first: boolean, second: boolean, third = false, fourth = false): number {
  return Number(first) | (Number(second) << 1) | (Number(third) << 2) | (Number(fourth) << 3)
}
