import type { DetachedAroundHandle } from "./run-ports.ts"
import { toolContract, toolFlow } from "./tool-host-contract.ts"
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

type Waiter = {
  scope: number
  resolve(value: ToolExecutionResult): void
  reject(reason: unknown): void
}

/** Only callbacks and the caller-facing next() promise live in the host. */
export function runToolAround(policies: readonly ToolInterceptor[], capability: Capability) {
  const mailbox = new RunReadyMailbox<AroundReceipt>()
  const waiting = new Map<number, Waiter>()
  type TimedSlot = {
    root: number
    pending: Set<Promise<void>>
    reason?: unknown
    cancel: () => void
  }
  const timed = new Map<number, TimedSlot>()
  let nextRequest = 0
  const owner = {
    wrap(invoke: () => unknown) { return function next() { return invoke() } },
    policies, cap: capability, timed, waiting, mailbox, track: trackHost,
    closed: undefined as { reason: unknown } | undefined,
    open({ slot, invocation }: AroundEffect & { invocation: number }) {
      return new Promise<ToolExecutionResult>((resolve, reject) => {
        const request = toolFlow<number>("reserve", nextRequest++)
        waiting.set(request, { scope: slot, resolve, reject })
        mailbox.post({ slot, receipt: { kind: "next", invocation, request } })
      })
    },
  }

  function watch(slot: number, root: number, timer: ReturnType<typeof runPipelineTimer>) {
    const work: TimedSlot = { root, pending: new Set(), cancel: () => undefined }
    timed.set(slot, work)
    toolFlow("watch", { owner, slot, work }, timer)
  }

  function dispatch(effect: AroundEffect): void {
    toolFlow("around", owner, effect, timed.get(effect.slot))
  }
  async function finishDetached(handle: DetachedAroundHandle, ticket: DetachedAroundTicket, signal: AbortSignal) {
    const cancelled = () => close(signal.reason)
    signal.addEventListener("abort", cancelled, { once: true })
    if (signal.aborted) cancelled()
    try {
      let step: Pick<DetachedAroundTicket, "actions" | "done"> = ticket
      while (!signal.aborted) {
        for (const action of step.actions) dispatch(action)
        if (step.done) {
          close(new Error(toolContract().continuationClosed))
          break
        }
        const receipts = await mailbox.take()
        if (receipts.length === 0) break
        step = JSON.parse(handle.resume(JSON.stringify(receipts))) as typeof step
      }
    } finally {
      signal.removeEventListener("abort", cancelled)
      handle.free?.()
    }
  }

  function close(reason: unknown): void {
    owner.closed = { reason }
    for (const work of timed.values()) work.cancel()
    timed.clear()
    mailbox.close()
    for (const waiter of waiting.values()) waiter.reject(reason)
    waiting.clear()
  }

  return {
    dispatch, finishDetached, watch,
    perform(effects: readonly AroundEffect[]): AroundReceipt[] | Promise<AroundReceipt[]> {
      for (const effect of effects) dispatch(effect)
      return mailbox.take()
    },
    close,
  }
}
