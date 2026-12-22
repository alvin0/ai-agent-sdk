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
  const timed = new Map<number, unknown>()
  const owner = {
    policies, cap: capability, timed, waiting: new Map(), nextRequest: 0, mailbox, trackHost,
    closed: undefined, noop: () => undefined,
    continuation(action: AroundEffect) {
      return function next(): Promise<ToolExecutionResult> {
        return toolFlow("aroundNext", owner, action, timed.get(action.slot))
      }
    },
  }
  return {
    dispatch(effect: AroundEffect) { toolFlow("around", owner, effect, timed.get(effect.slot)) },
    watch(slot: number, root: number, timer: ReturnType<typeof runPipelineTimer>) {
      toolFlow("watch", owner, { slot, root }, timer)
    },
    finishDetached(handle: DetachedAroundHandle, ticket: DetachedAroundTicket, signal: AbortSignal) {
      return toolFlow<Promise<void>>("aroundFinish", owner, handle, { ticket, signal })
    },
    perform(effects: readonly AroundEffect[]): AroundReceipt[] | Promise<AroundReceipt[]> {
      return toolFlow("aroundPerform", owner, effects)
    },
    close(reason: unknown) { toolFlow("aroundClose", owner, reason) },
  }
}
