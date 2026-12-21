import { toolContract } from "./tool-host-contract.ts"
import { settlesWithin, waitForHost } from "./run-host-executor.ts"
import type { BatchLease as Handles } from "./run-leases.ts"
import { pipelineTeardown } from "./run-settlement.ts"
import type { Completion, Effect, StartedReceipt, ToolSettlement } from "./run-protocol.ts"

export function toolBatch(handles: Handles) {
  const { started, timers, signal, programs, inFlightTools, teardown, errors, failed, forget, retireTimer } = handles
  const contract = toolContract()
  function drain(receipt?: StartedReceipt) {
    const scope = handles.scope()
    const pending = inFlightTools.size > 0
    const aborted = scope?.signal.aborted
    if (receipt) {
      if (receipt.kind !== "fault" || !scope || aborted) return
      scope.controller.abort(errors[receipt.error])
    } else if (pending) {
      scope?.controller.abort(errors.at(-1))
    }
    if (pending) return settleTools(inFlightTools, scope ? scope.signal : signal, teardown)
    return
  }
  function dispose() {
    const scope = handles.scope()
    if (scope && !scope.signal.aborted) scope.controller.abort(new Error(contract.consumerStopped))
    scope?.dispose()
  }
  function settle({ id, slots }: Extract<Effect, { kind: "settleTools" }>): Completion | Promise<Completion> {
    const results: ToolSettlement[] = []
    const calls = slots.values()
    function publish(slot: number, outcome: StartedReceipt) {
      const close = programs?.closes.get(slot)
      if (close) {
        programs!.closes.delete(slot)
        programs!.deadlines.delete(slot)
        const reason = signal.reason
        close(reason ?? new Error(contract.programDone))
      }
      const meta = outcome.kind === "result" ? outcome.result.meta : undefined
      if (meta !== undefined) {
        handles.metadata(slot, meta!)
      }
      results.push({ slot, outcome })
      return drain(outcome)
    }
    function advance(): Completion | Promise<Completion> {
      for (const slot of calls) {
        const task = started.get(slot)
        if (task === undefined) throw new Error(contract.invalidSlot)
        started.delete(slot)
        const work = task instanceof Promise ? task.then(value => publish(slot, value)) : publish(slot, task)
        if (work) return work.then(advance)
      }
      return { kind: "toolsSettled", id, results }
    }
    const reply = advance()
    return reply instanceof Promise ? reply.catch(error => failed(id, error)) : reply
  }
  function wave<T>(
    effect: Extract<Effect, { kind: "toolPolicy" | "toolAfter" }>,
    run: () => T | Promise<T>, accept: (value: T) => Completion,
    hold?: (reason: unknown) => Promise<unknown> | undefined,
  ): Completion | Promise<Completion> {
    const { slot, id } = effect
    const timer = timers.get(slot)
    const review = effect.kind === "toolAfter"
    if (timer === undefined) {
      const value = run()
      return value instanceof Promise ? value.then(accept) : accept(value)
    }
    const pending = timer.read(run, hold)
    const finish = (reply: Awaited<typeof pending>): Completion => {
      if (reply.kind !== "settled") {
        retireTimer(slot)
        if (!review) forget(slot)
        return { kind: "toolDeadline", id }
      }
      if (review) retireTimer(slot)
      return accept(reply.value)
    }
    return pending instanceof Promise ? pending.then(finish, error => failed(id, error)) : finish(pending)
  }
  return { settle, wave, drain, dispose }
}

export async function settleTools(
  tools: ReadonlySet<Promise<StartedReceipt>>, signal: AbortSignal, timeoutMs: number,
): Promise<void> {
  const done = Promise.allSettled(tools)
  let interrupted = false
  try { await waitForHost(done, signal) }
  catch { interrupted = true }
  if (interrupted) {
    const settled = await settlesWithin(done, timeoutMs)
    if (!settled) throw pipelineTeardown(timeoutMs, signal.reason)
  }
}
