import type { GenerateOptions } from "../../contract/index.ts"
import type { SpillRecord } from "../../agent/tool/output-budget/types.ts"
import type { Completion, Effect } from "./run-protocol.ts"
import type { EffectLease } from "./run-leases.ts"
import type { Action } from "./run-effect-ports.ts"
import { type HookContext, invokeTimedHook } from "./run-callbacks.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import { safeErrorRecord } from "../../observation/index.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { toolContract } from "./tool-host-contract.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { modelInput } from "./run-model-input.ts"

export type Checkpoint = { checkpoint: { id: number; input: GenerateOptions } | undefined }
export interface PendingCallback {
  immediate: boolean
  context?: HookContext | undefined
  complete: ((value: unknown) => Completion) | undefined
  reject: ((error: unknown) => Completion) | undefined
}

function rejection(id: number, kind: "checkpointModel" | "toolCheckpoint", cause: unknown) {
  const diagnostic = effectReceipt("checkpointDiagnostic", cause, { safeErrorRecord })
  return { kind, id, failure: messageOf(cause), diagnostic }
}

function bounded(context: HookContext | undefined, signal: AbortSignal,
  call: (current: AbortSignal) => void | Promise<void>) {
  if (context?.hookTiming === undefined) return call(signal)
  return invokeTimedHook(signal, context.hookTiming, call)
}

function modelCheckpoint(host: EffectLease, effect: Action<"checkpointModel">, task: PendingCallback,
  port: Checkpoint) {
  const { direct, request, signal } = host
  const input = modelInput(request, effect, task.context?.modelTools, direct?.forcedSystem, direct?.trailingSchemas)
  const { id } = effect
  task.complete = () => {
    port.checkpoint = { id, input }
    return { kind: "checkpointModel", id }
  }
  task.reject = error => rejection(id, "checkpointModel", error)
  return bounded(task.context, signal, current => direct!.hooks!.checkpoint!({
    ...host.loggerContext(), kind: "before-model-request", request: input,
    snapshot: deepFreeze(task.context!.snapshot!), signal: current,
  }))
}

function toolCheckpoint(host: EffectLease, effect: Action<"checkpointTool">, task: PendingCallback) {
  const { slot, id } = effect
  const timer = host.timers.get(slot)
  task.complete = value => {
    if (timer && (value as { kind?: string } | undefined)?.kind === "expired") {
      host.retireTimer(slot)
      host.forget(slot)
      return { kind: "toolDeadline", id }
    }
    host.remember(effect.args, task.context!.snapshot!)
    return { kind: "toolCheckpoint", id }
  }
  task.reject = cause => {
    host.forget(slot)
    if (cause instanceof ToolError && toolPolicy("broker", { op: "checkpoint", code: cause.code })) throw cause
    return rejection(id, "toolCheckpoint", cause)
  }
  const invoke = (caller: AbortSignal) => Promise.resolve(bounded(task.context, caller, signal =>
    host.direct!.hooks!.checkpoint!({ ...host.loggerContext(), kind: "before-tool-dispatch",
      call: deepFreeze(effect.call),
      snapshot: deepFreeze(task.context!.snapshot!), signal })))
  return timer ? timer.read(invoke, undefined, "checkpoint") : invoke(host.signal)
}

function spill(host: EffectLease, { request, id }: Action<"spillToolOutput">, task: PendingCallback) {
  const { text, toolName, callId } = request
  task.complete = value => {
    const saved = value as SpillRecord
    const noticeBytes = String(saved.bytes)
    const { retrieval, locator, bytes } = saved
    return { kind: "toolOutputSpilled", id, record: {
      noticeBytes, retrieval: typeof retrieval === "string" ? retrieval : null,
      locator: typeof locator === "string" ? locator : null, bytes: typeof bytes === "number" ? bytes : null,
    } }
  }
  task.reject = () => ({ kind: "toolOutputSpilled", id, record: undefined })
  return host.direct!.spillStore!.save(text, { toolName, callId })
}

export function checkpoint(host: EffectLease, effect: Effect, task: PendingCallback, port: Checkpoint) {
  switch (effect.kind) {
    case "checkpointModel": return modelCheckpoint(host, effect, task, port)
    case "checkpointTool": return toolCheckpoint(host, effect, task)
    case "spillToolOutput": return spill(host, effect, task)
    case "closeModel": return host.model.closeForFailure(effect.id, effect.abortMessage,
      host.direct?.modelTeardownMs ?? toolContract().teardownMs)
    default: task.immediate = true
  }
}
