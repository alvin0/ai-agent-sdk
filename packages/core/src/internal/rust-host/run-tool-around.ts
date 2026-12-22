import type { DetachedAroundHandle } from "./run-ports.ts"
import { toolFlow } from "./tool-host-contract.ts"
import { trackHost } from "./host-executor.ts"
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"
import type { ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import { RunReadyMailbox } from "./run-ready-mailbox.ts"
import type { runPipelineTimer } from "./run-pipeline-timer.ts"
import type { AroundEffect, AroundReceipt, BodyValue, Failure } from "./run-interceptors.ts"
export type { AroundEffect, AroundReceipt, BodyValue } from "./run-interceptors.ts"

export type { DetachedAroundHandle } from "./run-ports.ts"

export type DetachedAroundTicket = { id: number; actions: AroundEffect[]; done: boolean }

type Capability = {
  context(id: number): ToolCallContext
  execute(id: number): BodyValue | Promise<BodyValue>
  fault(value: unknown): Failure
  getError(id: number): unknown
}

/** Only callbacks and the caller-facing next() promise live in the host. */
export function runToolAround(policies: readonly ToolInterceptor[], capability: Capability) {
  const mailbox = new RunReadyMailbox<AroundReceipt>()
  type TimedSlot = {
    root: number
    pending: Set<Promise<void>>
    reason?: unknown
    cancel: () => void
  }
  const timed = new Map<number, TimedSlot>()
  type Hook = Extract<AroundEffect, { kind: "invoke" }>
  type Body = Extract<AroundEffect, { kind: "execute" }>
  function callback({ slot, invocation }: Hook, result: ToolExecutionResult) {
    owner.post({ slot, receipt: { kind: "callback", invocation, value: { kind: "returned", result } } })
  }
  function callbackFailed({ slot, invocation }: Hook, error: unknown) {
    owner.post({ slot, receipt: { kind: "callback", invocation, value: { kind: "threw", ...capability.fault(error) } } })
  }
  function body({ slot, invocation }: Body, outcome: BodyValue) {
    owner.post({ slot, receipt: { kind: "body", invocation, outcome } })
  }
  function bodyFailed(action: Body, error: unknown) {
    body(action, { kind: "threw", ...capability.fault(error) })
  }
  const owner = {
    policies, cap: capability, timed, waiting: new Map(), nextRequest: 0, mailbox, callback, callbackFailed, body, bodyFailed,
    post(row: AroundReceipt) {
      // Preserve the observable slot lookup even before the first timer is armed.
      timed.get(row.slot)
      mailbox.post(row)
    },
    postTimed(row: AroundReceipt) { toolFlow("aroundPost", owner, row, timed.get(row.slot)) },
    invoke(action: Hook, policy: ToolInterceptor, hook: NonNullable<ToolInterceptor["around"]>) {
      function next(): Promise<ToolExecutionResult> {
        return toolFlow("aroundNext", owner, action, timed.get(action.slot))
      }
      return Promise.resolve(hook.call(policy, capability.context(action.args), next))
    },
    execute(action: Body) { return capability.execute(action.args) },
    awaitCallback(action: Hook, task: Promise<ToolExecutionResult>) {
      const pending = task.then(value => callback(action, value), error => callbackFailed(action, error))
      trackHost(timed.get(action.slot)?.pending, pending)
    },
    awaitBody(action: Body, task: Promise<BodyValue>) {
      const pending = task.then(value => body(action, value), error => bodyFailed(action, error))
      trackHost(timed.get(action.slot)?.pending, pending)
    },
    closed: undefined as { reason: unknown } | undefined,
  }

  function watch(slot: number, root: number, timer: ReturnType<typeof runPipelineTimer>) {
    const work: TimedSlot = { root, pending: new Set(), cancel: () => undefined }
    timed.set(slot, work)
    toolFlow("watch", { owner, slot, work }, timer)
  }

  function dispatch(effect: AroundEffect): void {
    toolFlow("around", owner, effect, timed.get(effect.slot))
  }
  return {
    dispatch, watch,
    finishDetached(handle: DetachedAroundHandle, ticket: DetachedAroundTicket, signal: AbortSignal) {
      return toolFlow<Promise<void>>("aroundFinish", owner, handle, { ticket, signal })
    },
    perform(effects: readonly AroundEffect[]): AroundReceipt[] | Promise<AroundReceipt[]> {
      return toolFlow("aroundPerform", owner, effects)
    },
    close(reason: unknown) { toolFlow("aroundClose", owner, reason) },
  }
}
