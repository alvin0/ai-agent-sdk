import { resumeHost, joinHost } from "./host-executor.ts"
import { toolFlow } from "./tool-host-contract.ts"
import { settlesWithin, waitForHost } from "./run-host-executor.ts"
import type { BatchLease as Handles } from "./run-leases.ts"
import { pipelineTeardown } from "./run-settlement.ts"
import type { Completion, Effect, StartedReceipt, ToolSettlement } from "./run-protocol.ts"

export function toolBatch(handles: Handles) {
  const owner = { handles, settleTools }
  function drain(receipt?: StartedReceipt): Promise<void> | undefined {
    return toolFlow("drain", owner, receipt)
  }
  function dispose(): void { toolFlow("dispose", owner) }
  function settle({ id, slots }: Extract<Effect, { kind: "settleTools" }>): Completion | Promise<Completion> {
    const results: ToolSettlement[] = []
    const state = { owner, append(slot: number, outcome: StartedReceipt) { results.push({ slot, outcome }) } }
    const reply = joinHost<number, StartedReceipt, Completion>(slots,
      slot => toolFlow("takeSlot", handles.started, slot),
      (slot, outcome) => toolFlow("publish", state, slot, outcome),
      () => ({ kind: "toolsSettled", id, results }))
    return reply instanceof Promise ? reply.catch(error => handles.failed(id, error)) : reply
  }
  function wave<T>(
    effect: Extract<Effect, { kind: "toolPolicy" | "toolAfter" }>,
    run: () => T | Promise<T>, accept: (value: T) => Completion,
    hold?: (reason: unknown) => Promise<unknown> | undefined,
  ): Completion | Promise<Completion> {
    const { slot, id, kind } = effect
    return toolFlow("wave", handles.timers.get(slot), run, {
      owner, slot, id, kind, accept, hold, resume: resumeHost, failed: (error: unknown) => handles.failed(id, error),
    })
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
