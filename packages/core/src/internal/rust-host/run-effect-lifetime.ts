import { effectReceipt } from "./run-effect-binding.ts"
import type { runToolAround, DetachedAroundTicket } from "./run-tool-around.ts"
import type { runAbortScope } from "./run-abort-scope.ts"
import type { ModelPort as Model } from "./run-engine-model.ts"
import type { toolHandles } from "./run-tool-handles.ts"
import { settlesWithin, waitForHost } from "./run-host-wait.ts"
import { pipelineTeardown } from "./run-settlement.ts"
import type { StartedReceipt } from "./run-protocol.ts"

export async function releaseEffects(
  host: { release(): void }, leases: ReturnType<typeof toolHandles>, model: Model,
  drain: () => Promise<void> | undefined, dispose: () => void, policy: { close(reason: unknown): void } | undefined,
  closeReason: () => unknown, closeAround: () => Promise<unknown> | undefined,
) {
  let first: { error: unknown } | undefined
  const capture = (error: unknown) => { first ??= { error } }
  const inFlightTools = effectReceipt<ReadonlySet<unknown>>("releaseEffects",
    { host, leases, policy, closeReason, capture })
  // Observe concurrent teardown immediately, even while model.close is pending.
  let cleanup: Promise<unknown> | undefined
  try { cleanup = closeAround()?.catch(capture) } catch (error) { capture(error) }
  try { await model.close() } catch (error) { capture(error) }
  if (cleanup) await cleanup
  try { if (inFlightTools.size) await drain() } catch (error) { capture(error) }
  try { if (leases.scope()) dispose() } catch (error) { capture(error) }
  if (first) throw first.error
}

type Release = Parameters<typeof releaseEffects>

/** Release all that the run holds. */
export function releaseRun(run: {
  capabilities: Release[0]; leases: Release[1]; model: Release[2]; drainTools: Release[3]; disposeTools: Release[4]
  policy: { port: Release[5] } | undefined; closeReason: Release[6]; closeAround: Release[7]
}) {
  const { capabilities, leases, model, drainTools, disposeTools, policy, closeReason, closeAround } = run
  return releaseEffects(capabilities, leases, model, drainTools, disposeTools, policy?.port, closeReason, closeAround)
}

type AroundLease = { scope: ReturnType<typeof runAbortScope>; port: ReturnType<typeof runToolAround> }

export function finishDetached(
  work: AroundLease, handle: Parameters<AroundLease["port"]["finishDetached"]>[0], ticket: DetachedAroundTicket,
) {
  void work.port.finishDetached(handle, ticket, work.scope.signal).catch(error => {
    work.port.close(error)
  }).finally(() => work.scope.dispose()).catch(() => { /* Detached, no waiting consumer. */ })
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
