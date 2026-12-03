import { getRustRuntime } from '../../internal/rust-runtime/index.ts'

export const modelUsageAction = { keep: 0, estimate: 1, require: 2, warn: 3, checkBudget: 4 } as const
export const terminalDeliveryAction = { accepted: 0, failed: 1, auditFailed: 2 } as const
export const deliveryComplete = 4
export const deliveryBoundaryMask = 3

export function modelUsagePlan(policy: string, incomplete: boolean, cumulativeBudget: boolean): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.runModelUsagePlan(policy, incomplete, cumulativeBudget)
  if (!incomplete) return modelUsageAction.keep
  if (policy === 'estimate') return modelUsageAction.estimate
  if (policy === 'fail') return modelUsageAction.require
  return policy === 'warn' && cumulativeBudget ? modelUsageAction.checkBudget : modelUsageAction.warn
}

export function runDeliveryPlan(reached: number, operational: boolean, rejected: number, pending: number): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.runDeliveryPlan(reached, operational, rejected, pending)
  const required = operational ? 0 : Math.max(1, reached)
  const complete = rejected === 0 && pending === 0 && reached >= required
  return required | (complete ? deliveryComplete : 0)
}

export function runTerminalDelivery(accepted: boolean, durable: boolean, audit: boolean): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.runTerminalDelivery(accepted, durable, audit)
  if (accepted && durable) return terminalDeliveryAction.accepted
  return audit ? terminalDeliveryAction.auditFailed : terminalDeliveryAction.failed
}
