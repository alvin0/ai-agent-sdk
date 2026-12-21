import { toolContract } from "./tool-host-contract.ts"
// Charged policy for callback arguments and verdicts not yet carried by Rust.
import type { PreToolDecision, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import type { PolicyReceipt } from "./run-interceptors.ts"
import type { ToolCapabilities } from "./run-tool-policy.ts"

export function bound<T>(value: T | undefined, port: keyof ReturnType<typeof toolContract>["missing"]): T {
  if (value === undefined) throw new Error(toolContract().missing[port])
  return value
}

export function parseReplacement(capabilities: ToolCapabilities, id: number | undefined,
  retained: unknown[], handle: number): PolicyReceipt {
  const args = bound(Object.hasOwn(retained, handle) ? id : undefined, "replacement")
  try { return { kind: "hookParsed", args: capabilities.replace(args, retained[handle]) } }
  catch { return { kind: "hookParsed", args: null } }
}

export function approvalPort(capabilities: ToolCapabilities, pending: unknown) {
  return bound(pending === undefined ? capabilities.approve : undefined, "broker")
}

export function brokerReceipt(answer: unknown): PolicyReceipt {
  return { kind: "broker", answer: typeof answer === "string" ? answer : "" }
}

export function policyWaiter<T extends { epoch: number }>(pending: T | undefined, epoch: number) {
  return bound(pending?.epoch === epoch ? pending : undefined, "continuation")
}

export function invalidReplacement(): PreToolDecision {
  return { ...toolContract().invalidReplacement }
}

export function permissionReceipt(answer: Awaited<ReturnType<NonNullable<ToolInterceptor["permission"]>>>,
  capabilities: ToolCapabilities, args: number): PolicyReceipt {
  // Match ToolAuthorization.approve: denial and abort never inspect a replacement.
  if (answer.decision === "deny") {
    const { reason, by } = answer
    return { kind: "permission", answer: { decision: "deny", ...(reason !== undefined && { reason }), ...(by !== undefined && { by }) } }
  }
  if (answer.decision === "abort") {
    const reason = answer.reason
    return { kind: "permission", answer: { decision: "abort", ...(reason !== undefined && { reason }) } }
  }
  let updatedArgs: number | undefined
  if (answer.updatedArgs !== undefined) {
    const value = answer.updatedArgs
    try { updatedArgs = capabilities.replace(args, value) }
    catch { return { kind: "invalidArguments" } }
  }
  return { kind: "permission", answer: {
    ...(answer.decision === "allow" && { decision: "allow" as const }),
    ...(updatedArgs !== undefined && { updatedArgs }),
  } }
}

export function aroundCallback(callback: ToolInterceptor | undefined) {
  const hook = callback?.around
  if (hook === undefined) throw new Error(toolContract().missing.around)
  return { callback, hook }
}

export function reserveContinuation(request: number) {
  if (request > toolContract().limit) throw new Error(toolContract().missing.request)
  return request
}

export function continuation<T extends { slot: number }>(pending: T | undefined, slot: number) {
  if (pending?.slot !== slot) throw new Error(toolContract().missing.continuation)
  return pending
}
