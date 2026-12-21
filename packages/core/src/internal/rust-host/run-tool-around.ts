import type { DetachedAroundHandle } from "./run-ports.ts"
import { aroundCallback, continuationCancellation, continuation, continuationClosed, continuationResult, reserveContinuation } from "./tool-continuation.ts"
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"
import type { ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import { RunReadyMailbox } from "./run-ready-mailbox.ts"
import type { runPipelineTimer } from "./run-pipeline-timer.ts"
import type { AroundEffect, AroundReceipt, BodyValue, Failure, Value } from "./run-interceptors.ts"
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
  slot: number
  resolve(value: ToolExecutionResult): void
  reject(reason: unknown): void
}

/** Only callbacks and the caller-facing next() promise live in the host. */
export function runToolAround(policies: readonly ToolInterceptor[], capability: Capability) {
  const mailbox = new RunReadyMailbox<AroundReceipt>()
  const waiters = new Map<number, Waiter>()
  type TimedSlot = {
    root: number
    pending: Set<Promise<void>>
    reason?: unknown
    cancel: () => void
  }
  const timed = new Map<number, TimedSlot>()
  let nextRequest = 0
  let closed: { reason: unknown } | undefined
  function returned<T>(slot: number, value: T | Promise<T>, resolve: (value: T) => void, reject: (error: unknown) => void) {
    // Hook results enter through Promise.resolve exactly once. Body receipts
    // are internal values or native promises, never user-owned thenables.
    if (value instanceof Promise) {
      const pending = value.then(resolve, reject)
      const work = timed.get(slot)
      if (work !== undefined) {
        work.pending.add(pending)
        void pending.then(() => work.pending.delete(pending), () => work.pending.delete(pending))
      }
    } else resolve(value)
  }

  function post(slot: number, invocation: number, receipt: AroundReceipt["receipt"]): void {
    const work = timed.get(slot)
    if (work?.reason !== undefined) return
    if (work?.root === invocation) {
      work.cancel()
      timed.delete(slot)
    }
    mailbox.post({ slot, receipt })
  }

  function watch(slot: number, root: number, timer: ReturnType<typeof runPipelineTimer>) {
    const work: TimedSlot = { root, pending: new Set(), cancel: () => undefined }
    timed.set(slot, work)
    work.cancel = timer.watch(reason => {
      work.reason = reason
      for (const [request, waiter] of waiters) {
        if (waiter.slot !== slot) continue
        waiters.delete(request)
        waiter.reject(reason)
      }
      return work.pending.size === 0 ? undefined : Promise.allSettled(work.pending)
    }, () => mailbox.post({ slot, receipt: { kind: "pipelineExpired" } }),
    error => mailbox.post({ slot, receipt: { kind: "pipelineExpired", failure: capability.fault(error) } }))
  }

  function invoke({ slot, invocation, args, policy }: Extract<AroundEffect, { kind: "invoke" }>): void {
    const { callback, hook } = aroundCallback(policies[policy])
    function next(): Promise<ToolExecutionResult> {
      const cancellation = continuationCancellation(closed, timed.get(slot))
      if (cancellation) return Promise.reject(cancellation.reason)
      return new Promise((resolve, reject) => {
        const request = reserveContinuation(nextRequest++)
        waiters.set(request, { slot, resolve, reject })
        mailbox.post({ slot, receipt: { kind: "next", invocation, request } })
      })
    }
    const finish = (value: Value) => post(slot, invocation, { kind: "callback", invocation, value })
    const failed = (reason: unknown) => finish({ kind: "threw", ...capability.fault(reason) })
    try {
      returned(slot, Promise.resolve(hook.call(callback, capability.context(args), next)), result => finish({ kind: "returned", result }), failed)
    } catch (error) {
      failed(error)
    }
  }

  function execute({ slot, invocation, args }: Extract<AroundEffect, { kind: "execute" }>): void {
    const finish = (outcome: BodyValue) => post(slot, invocation, { kind: "body", invocation, outcome })
    const failed = (reason: unknown) => finish({ kind: "threw", ...capability.fault(reason) })
    try {
      returned(slot, capability.execute(args), finish, failed)
    } catch (error) {
      failed(error)
    }
  }

  function resolve({ slot, request, value }: Extract<AroundEffect, { kind: "resolve" }>): void {
    const pending = continuation(waiters.get(request), slot)
    waiters.delete(request)
    if (value.kind === "returned") {
      pending.resolve(continuationResult(value.result))
    } else {
      pending.reject(capability.getError(value.error))
    }
  }

  function dispatch(effect: AroundEffect): void {
    if (timed.get(effect.slot)?.reason !== undefined) return
    switch (effect.kind) {
      case "invoke": invoke(effect); break
      case "execute": execute(effect); break
      case "resolve": resolve(effect); break
    }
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
          close(continuationClosed())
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
    closed = { reason }
    for (const work of timed.values()) work.cancel()
    timed.clear()
    mailbox.close()
    for (const waiter of waiters.values()) waiter.reject(reason)
    waiters.clear()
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
