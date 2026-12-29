import type { ModelPort as Model } from "./run-engine-model.ts"
import type { toolHandles } from "./run-tool-handles.ts"
import { settlesWithin, waitForHost } from "./run-host-wait.ts"
import { pipelineTeardown } from "./run-settlement.ts"

export async function releaseEffects(
  host: { release(): void }, leases: ReturnType<typeof toolHandles>, model: Model,
  drain: () => Promise<void> | undefined, dispose: () => void, policy: { close(reason: unknown): void } | undefined,
  closeReason: () => unknown,
) {
  let first: { error: unknown } | undefined
  const capture = (error: unknown) => { first ??= { error } }
  const inFlightTools = releaseHandles(host, leases, policy, closeReason, capture)
  try { await model.close() } catch (error) { capture(error) }
  try { if (inFlightTools.size) await drain() } catch (error) { capture(error) }
  try { if (leases.scope()) dispose() } catch (error) { capture(error) }
  if (first) throw first.error
}

type Release = Parameters<typeof releaseEffects>

/** Release all that the run holds. */
function releaseRun(run: {
  capabilities: Release[0]; leases: Release[1]; model: Release[2]; drainTools: Release[3]; disposeTools: Release[4]
  policy: { port: Release[5] } | undefined; closeReason: Release[6]
}) {
  const { capabilities, leases, model, drainTools, disposeTools, policy, closeReason } = run
  return releaseEffects(capabilities, leases, model, drainTools, disposeTools, policy?.port, closeReason)
}

export async function settleTools(
  tools: ReadonlySet<Promise<unknown>>, signal: AbortSignal, timeoutMs: number,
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

function releaseHandles(host: Release[0], leases: Release[1], policy: Release[5], closeReason: Release[6],
  capture: (error: unknown) => void) {
  const { timers, retireTimer, programs, inFlightTools } = leases
  function attempt(action: () => unknown) {
    try { return action() }
    catch (error) { capture(error); return undefined }
  }
  attempt(() => host.release())
  if (timers.size) for (const slot of timers.keys()) attempt(() => retireTimer(slot))
  const reason = attempt(closeReason)
  if (policy) attempt(() => policy.close(reason))
  if (programs) {
    for (const close of programs.closes.values()) attempt(() => close(reason))
    programs.closes.clear()
    programs.retained.clear()
  }
  attempt(() => leases.release())
  return inFlightTools
}

type Owner = Parameters<typeof releaseRun>[0] & {
  entered(): void
  remember(id: number, snapshot: unknown): void
  hasEntered: boolean
  closeRun(): Promise<void>
  signal: AbortSignal
  errors: unknown[]
  retireToolTimers(slots?: readonly number[]): void
}

export function bindRelease(value: object) {
  const run = value as Owner
  const { leases } = run
  run.entered = () => { run.hasEntered = true }
  run.remember = (id, snapshot) => {
    if (leases.programs) leases.capability(id).checkpoint = snapshot
  }
  run.closeReason = () => run.signal.reason ?? run.errors.at(-1)
  run.closeRun = () => releaseRun(run)
  run.retireToolTimers = slots => {
    if (slots === undefined) return
    for (const slot of slots) {
      leases.retireTimer(slot)
      leases.forget(slot)
    }
  }
}
