import { toolContract } from "./tool-host-contract.ts"
// Promise slots are scoped to a Rust invocation.
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"

export { aroundCallback, continuation, reserveContinuation } from "./tool-interceptor-decisions.ts"

export function continuationResult(result: ToolExecutionResult, contract: ReturnType<typeof toolContract> = toolContract()) {
  const failed = result.isError === true
  const present = Object.hasOwn(result, "value")
  return failed || present ? result : { ...result, [contract.callbacks.continueValue]: undefined }
}

export const continuationClosed = () => new Error(toolContract().continuationClosed)

export function continuationCancellation(closed?: { reason: unknown }, timed?: { reason?: unknown }) {
  const interrupted = timed?.reason !== undefined
  return closed ?? (interrupted ? timed : undefined)
}
