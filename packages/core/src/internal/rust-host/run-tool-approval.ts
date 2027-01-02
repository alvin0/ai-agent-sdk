import type { ApprovalRequest, ApprovalDecision } from "../../agent/tool/approval.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { PreToolDecision, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import type { ToolCapabilities } from "./run-tool-policy.ts"
import type { PolicyEffect, PolicyReceipt } from "./run-interceptors.ts"
import type { RunReadyMailbox } from "./run-ready-mailbox.ts"
import { brokerReceipt } from "./tool-interceptor-decisions.ts"
import { missing, toolContract } from "./tool-host-contract.ts"

type Permission = Awaited<ReturnType<NonNullable<ToolInterceptor["permission"]>>>
type Action<T> = Extract<PolicyEffect, { kind: T }>
type ApprovalAction = Exclude<PolicyEffect, Action<"hook" | "parseHook" | "invoke" | "resolve">>

type Port = {
  policies: readonly ToolInterceptor[]
  cap: ToolCapabilities
  mailbox: RunReadyMailbox<PolicyReceipt>
  watch(task: Promise<unknown>): void
  track(task: Promise<unknown>): void
  settle?: (() => void) | undefined
  asked: PreToolDecision | undefined
  answer: Promise<PolicyReceipt> | undefined
  replacing: Permission | undefined
}

// An interceptor may expose a different value to each reader.
function reason(port: Port, stated?: string | null) {
  return port.asked === undefined ? stated ?? undefined : (port.asked as { reason?: string }).reason
}

function refusal(port: Port) {
  const value = reason(port)
  if (value != null && typeof value !== "string") throw new TypeError("the reason of a tool decision must be a string")
  return value === undefined ? {} : { reason: value }
}

function account(port: Port, request: ApprovalRequest, signal: AbortSignal) {
  const ledger = port.cap.approvalLedger
  if (!ledger) return
  const { callId: toolCallId, toolName } = request
  const id = ledger.startOperation("user-input", { toolCallId, data: { action: "approval", toolName } })
  if (id === undefined) return
  return (answer: ApprovalDecision | undefined, failed: boolean, error?: unknown) => {
    port.settle = () => {
      const status = effectReceipt<"success" | "error" | "aborted">(
        "turnApprovalStatus", answer, failed, signal.aborted)
      ledger.endOperation(id, status, error === undefined ? {} : { error })
    }
  }
}

function broker(port: Port, effect: Action<"broker">) {
  const { cap } = port
  const approve = port.answer === undefined ? cap.approve : undefined
  if (approve === undefined) missing("broker")
  const context = cap.context(effect.args)
  const { request, pending } = approve.call(cap, context,
    reason(port, effect.reason) === undefined ? undefined : reason(port, effect.reason))
  // A caller-owned operation can fail before the broker settles.
  if (cap.approvalLedger) void pending.catch(() => undefined)
  const record = account(port, request, context.signal)
  port.answer = Promise.resolve(pending).then(answer => {
    record?.(answer, false)
    const receipt = brokerReceipt(answer)
    if (answer === "deny") Object.assign(receipt, refusal(port))
    return receipt
  }).catch(error => {
    record?.(undefined, true, error)
    return { ...cap.fault(error), kind: "failure" as const }
  })
  port.watch(port.answer)
  port.mailbox.post({ kind: "brokerStarted", request })
}

function awaitBroker(port: Port) {
  const pending = port.answer
  if (pending === undefined) missing("pending")
  port.answer = undefined
  void pending.then(receipt => {
    const settle = port.settle
    port.settle = undefined
    try {
      settle?.()
      port.mailbox.post(receipt)
    } catch (error) {
      port.mailbox.post({ ...port.cap.fault(error), kind: "failure" })
    }
  })
}

function confirmation(reply: Permission): PolicyReceipt {
  return { kind: "permission", answer: reply.decision === "allow" ? { decision: "allow" } : {} }
}

// Read only the fields selected by the discriminant. A replacement defers
// reading the final decision until the core has reviewed the new arguments.
function permissionAnswer(port: Port, id: number, reply: Permission): PolicyReceipt {
  if (reply.decision === "deny") {
    const { reason, by } = reply
    return { kind: "permission", answer: { decision: "deny",
      ...reason !== undefined && { reason }, ...by !== undefined && { by } } }
  }
  if (reply.decision === "abort") {
    const { reason } = reply
    return { kind: "permission", answer: { decision: "abort", ...reason !== undefined && { reason } } }
  }
  if (reply.updatedArgs === undefined) return confirmation(reply)
  const replacement = reply.updatedArgs
  let updatedArgs: number
  try { updatedArgs = port.cap.replace(id, replacement) }
  catch { return { ...toolContract().callbacks.replacementVerdict } }
  if (updatedArgs === undefined) return confirmation(reply)
  port.replacing = reply
  return { kind: "permission", answer: { updatedArgs, deferred: true } }
}

async function permission(port: Port, effect: Action<"permission">) {
  const policy = port.policies[effect.policy]
  const handler = policy?.permission
  if (handler === undefined) missing("permission")
  const reply = await handler.call(policy!, port.cap.context(effect.args), reason(port, effect.reason))
  port.mailbox.post(permissionAnswer(port, effect.args, reply))
}

async function denied(port: Port, effect: Action<"notifyDenial">) {
  const call = port.cap.context(effect.args)
  for (const index of effect.policies) {
    const policy = port.policies[index]
    const handler = policy?.denied
    if (handler === undefined) missing("denied")
    await handler.call(policy!, call, effect.reason, effect.by)
  }
  port.mailbox.post({ kind: "denied" })
}

/** Perform one of the application's outstanding approval operations. */
export function approvalEffect(port: Port, action: ApprovalAction) {
  switch (action.kind) {
    case "permission": return port.track(permission(port, action))
    case "notifyDenial": return port.track(denied(port, action))
    case "broker": return broker(port, action)
    case "explain": return port.mailbox.post({ kind: "explained", ...refusal(port) })
    case "awaitBroker": return awaitBroker(port)
    case "confirmPermission": {
      const answer = port.replacing
      port.replacing = undefined
      return port.mailbox.post(confirmation(answer!))
    }
    case "fatal": throw ToolError.fatal(action.message, action.code)
    default: throw new TypeError((action as PolicyEffect).kind)
  }
}
