import { effectReceipt } from "./run-effect-binding.ts"
import type { UsageEstimation, UsageReceipt } from "./run-receipts.ts"
export type { UsageEstimation, UsageReceipt } from "./run-receipts.ts"
import type { UsageEstimator } from "../../agent/accounting/report.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import { errorCodeOf, messageOf } from "../../errors/thrown-value.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { performWire } from "./host-executor.ts"
import { runAbortScope } from "./run-abort-scope.ts"

export const estimatorPorts = { deepFreeze, performWire, runAbortScope, errorCodeOf, messageOf }
export function estimateUsage(
  estimator: UsageEstimator, input: UsageEstimation, request: GenerateOptions, parent: AbortSignal,
): UsageReceipt | Promise<UsageReceipt> {
  return effectReceipt("estimate", estimator, input, request, parent, estimatorPorts)
}
