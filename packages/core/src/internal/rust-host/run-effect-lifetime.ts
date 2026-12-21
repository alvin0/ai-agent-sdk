import type { StartedReceipt } from "./run-protocol.ts"
import type { ToolDeadline } from "./run-tool-deadline.ts"
import type { runToolAround, DetachedAroundTicket } from "./run-tool-around.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { createApprovalRequest } from "../../agent/tool/approval.ts"
import type { ToolCallContext } from "../../agent/tool/pipeline-contract.ts"
export { bindEffectLogger } from "./run-effect-logger.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import type { runModelPort } from "./run-engine-model.ts"
import type { Capability, toolHandles } from "./run-tool-handles.ts"
import { settleTools, type toolBatch } from "./run-tool-batch.ts"

type Model = ReturnType<typeof runModelPort>

export function modelCapabilities(direct: RunCapabilities | undefined, accounting: boolean) {
  return direct === undefined ? undefined : {
    accounting: accounting ? true as const : undefined, native: direct.hasNativeTools || undefined,
    report: direct.requiresReport || undefined, policy: direct.usagePolicy === undefined ? undefined : true as const,
    observer: direct.observation === undefined ? undefined : true as const,
  }
}

export async function releaseEffects(
  host: { release(): void }, leases: ReturnType<typeof toolHandles>, model: Model,
  batch: () => ReturnType<typeof toolBatch>, policy: { close(reason: unknown): void } | undefined,
  closeReason: () => unknown, closeAround: () => Promise<unknown> | undefined,
) {
  const { timers, retireTimer, programs, inFlightTools } = leases
  let first: { error: unknown } | undefined
  const capture = (error: unknown) => { first ??= { error } }
  try { host.release() } catch (error) { capture(error) }
  for (const slot of timers.keys()) {
    try { retireTimer(slot) } catch (error) { capture(error) }
  }
  let reason: unknown
  try { reason = closeReason() } catch (error) { capture(error) }
  try { policy?.close(reason) } catch (error) { capture(error) }
  if (programs) {
    for (const close of programs.closes.values()) {
      try { close(reason) } catch (error) { capture(error) }
    }
    programs.closes.clear()
    programs.retained.clear()
  }
  try { leases.release() } catch (error) { capture(error) }
  // Observe concurrent teardown immediately, even while model.close is pending.
  let cleanup: Promise<unknown> | undefined
  try { cleanup = closeAround()?.catch(capture) } catch (error) { capture(error) }
  try { await model.close() } catch (error) { capture(error) }
  if (cleanup) await cleanup
  try { if (inFlightTools.size) await batch().drain() } catch (error) { capture(error) }
  try { if (leases.scope()) batch().dispose() } catch (error) { capture(error) }
  if (first) throw first.error
}

export function approvalBinding(direct: RunCapabilities | undefined) {
  if (direct?.approvals === undefined) return
  const { approvals, runId, conversationId } = direct
  return (call: ToolCallContext, reason?: string) => {
    const { callId, toolName, args, turn, step, signal } = call
    const request = createApprovalRequest({
      callId, toolName, args, turn, step, runId, conversationId, ...(reason === undefined ? {} : { reason }),
    })
    return { request, pending: approvals.request(request, signal) }
  }
}

export function aroundLease(signal: AbortSignal) {
  const controller = new AbortController()
  return {
    deadlines: new Map<number, ToolDeadline | undefined>(),
    capabilities: new Map<number, Capability>(),
    scope: { controller, ...runAbortScope(controller, signal) },
    active: new Set<Promise<StartedReceipt>>(),
  }
}

export type AroundLease = ReturnType<typeof aroundLease> & { port: ReturnType<typeof runToolAround> }

export function releaseAround(
  previous: AroundLease, reason: unknown, forget: (slot: number, id: number) => void, timeout: () => number,
) {
  previous.port.close(reason)
  previous.scope.controller.abort(reason)
  previous.scope.dispose()
  for (const [id, { slot }] of previous.capabilities) forget(slot, id)
  if (previous.active.size) return settleTools(previous.active, previous.scope.signal, timeout())
  return undefined
}

export function finishDetached(
  work: AroundLease, handle: Parameters<AroundLease["port"]["finishDetached"]>[0], ticket: DetachedAroundTicket,
) {
  void work.port.finishDetached(handle, ticket, work.scope.signal).catch(error => {
    work.port.close(error)
  }).finally(() => work.scope.dispose()).catch(() => { /* Detached, no waiting consumer. */ })
}
