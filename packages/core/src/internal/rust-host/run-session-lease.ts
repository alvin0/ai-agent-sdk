import { performWire, type WireAction } from "./host-executor.ts"
import { waitForHost } from "./run-host-executor.ts"
import { expireFreeSession, expireReleaseActive, expireReleaseEffects, expireUnregister, type SessionState } from "./run-leases.ts"
export type { SessionState } from "./run-leases.ts"
import { sessionActivationSnapshot } from "./agent-session-hooks.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { hostError, type RunBinding, type ReleaseReceipt, sessionBinding, sessionDiagnostics, sessionProfile } from "./session-bindings.ts"
import type { RunEffects, TerminalPublication } from "./run-host-executor.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { freezePacket } from "./freeze-packet.ts"
import { endLifecycleEffect } from "./run-lifecycle-admission.ts"
import { checkRunPublication, reportedFailure } from "./run-session-response.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentInvocationOptions, AgentResponse, AgentSessionSnapshot } from "../../agent/session-contract.ts"
import { AgentMemory } from "../../agent/memory/memory.ts"

export const states = new WeakMap<AgentSession, SessionState>()
export const observerRuns = new WeakMap<AgentSession, Promise<AgentResponse>>()
export const memoryExposed = new WeakSet<AgentSession>()
export const historyExposed = new WeakSet<AgentSession>()
export const closed = new WeakSet<AgentSession>()

function end(owner: AgentSession, state: SessionState, reason: "close" | "reset" | "error") {
  state.tracking?.tracker.delete(state.tracking.reference)
  expireUnregister(state)
  const current = state.lifecycleRun
  return state.lifecycle && endLifecycleEffect(state.engine, state.lifecycle, reason, owner.conversationId, current?.publish, current?.runId)
}

export async function finishDrive(
  owner: AgentSession, state: SessionState, effects: RunEffects, signal: AbortSignal, success: RunBinding["success"], run: () => Promise<TerminalPublication>,
): Promise<AgentResponse> {
  let terminal: AgentResponse | undefined
  const failures = {
    propagate: (cause: unknown) => cause,
    report: (cause: unknown, response: AgentResponse) => reportedFailure(cause, response.report),
  }
  let cleanup: keyof typeof failures = success.pending
  try {
    const result = await run()
    terminal = freezePacket(result.response)
    cleanup = success.published
    checkRunPublication(result, terminal, effects.errors)
    state.outcome = terminal.outcome
    if (signal.aborted) throw failures[success.aborted](signal.reason, terminal)
    return terminal
  } catch (reason) {
    const action = requireRustRuntime().coreJsGlue("diagnosticError", [
      "sessionFailure", reason, diagnosticErrorCode, success.caller, terminal !== undefined,
    ]) as { end?: "error"; brand?: ErrorConstructor; field: "report"; present: "report"; absent: "propagate" }
    if (action.end) await end(owner, state, action.end)
    const field = action.brand && reason instanceof action.brand && action.field in reason
    throw failures[field ? action.present : action.absent](reason, reason as AgentResponse)
  } finally {
    try {
      try {
        if (success.lease === "close")
          await end(owner, state, "close")
      } finally {
        expireReleaseEffects(state)
        await effects.close()
      }
    } catch (cause) {
      throw failures[cleanup](cause, terminal!)
    } finally { expireReleaseActive(state) }
  }
}

function seal(owner: AgentSession, state: SessionState) {
  state.sealed = true
  if (sessionProfile(owner).retained) state.retainedImages = state.history?.imageRetentionSnapshot()
  const checkpoint = state.engine.closedCheckpoint()
  state.checkpoint = checkpoint.slice(1)
  state.detachedUnanswered = checkpoint[0] === "1"
  expireFreeSession(state)
  state.engine.free?.()
}

function release(owner: AgentSession, kind: "cancel" | "reset" | "close", reason?: unknown) {
  const state = states.get(owner)
  if (!state) return
  const { active, closing } = state
  const finish = () => seal(owner, state)
  const notify = () => {
    const pending = end(owner, state, "close")
    return pending ? pending.finally(finish) : finish()
  }
  const cancel = (cause: unknown) => {
    active!.controller.abort(cause)
    return active!.done.then(() => {}, () => {})
  }
  if (kind === "close") {
    if (state.sealed) return
    if (closing) return closing
    if (active) return state.closing = cancel(hostError(sessionDiagnostics().closing)).then(notify)
    const pending = notify()
    if (pending) state.closing = pending
    return pending
  }
  const action = sessionBinding<ReleaseReceipt>({ release: {
    kind, sealed: state.sealed === true, closing: closing !== undefined, active: active !== undefined,
  } })
  return performWire<Promise<void> | undefined>(action, {
    released() {}, get busy() { return hostError(sessionDiagnostics().reset) }, join: () => closing,
    cancel: () => cancel(reason),
    reset() {
      const pending = end(owner, state, "reset")
      if (pending) void pending.then(finish, finish)
      else finish()
      states.delete(owner)
      historyExposed.delete(owner)
      memoryExposed.delete(owner)
    },
  })
}

export function resetExperimentalSession(owner: AgentSession): void { release(owner, "reset") }
export function cancelOwnedSession(owner: AgentSession, reason?: unknown) { return release(owner, "cancel", reason) }
export function closeExperimentalSession(owner: AgentSession) {
  closed.add(owner)
  return release(owner, "close")
}

export function trackSessionObserver(
  owner: AgentSession, observer: AgentInvocationOptions["onEvent"], result: Promise<AgentResponse>,
): Promise<AgentResponse> {
  if (observer === undefined) return result
  if (observerRuns.has(owner)) return result
  const publication = result.finally(() => { observerRuns.delete(owner) })
  observerRuns.set(owner, publication)
  return publication
}

export function experimentalSessionIdle(owner: AgentSession, signal?: AbortSignal): Promise<void> | undefined {
  const done = observerRuns.get(owner) ?? states.get(owner)?.active?.done
  const action = sessionBinding<WireAction>({ availability: {
    pending: done !== undefined, signal: signal !== undefined, aborted: signal?.aborted === true,
  } })
  const wait = () => waitForHost(done!, signal, undefined, undefined, true)
  return performWire<Promise<void> | undefined>(action, {
    inactive() {}, reject: () => Promise.reject(signal!.reason), settle: wait, subscribe: wait,
  })
}

export function experimentalSessionOutcome(owner: AgentSession): AgentResponse["outcome"] | undefined {
  return states.get(owner)?.outcome
}

export function experimentalSessionRunning(owner: AgentSession): boolean | undefined {
  // The public getter reads the actual pending host promise. A missing
  // session has no lease and falls through to the caller's own host.
  if (observerRuns.has(owner)) return true
  const state = states.get(owner)
  return state && state.active !== undefined
}

export function experimentalSessionSnapshot(owner: AgentSession): AgentSessionSnapshot | undefined {
  const state = states.get(owner)
  if (state === undefined) return undefined
  const checkpoint = retainedCheckpoint(owner, state)
  if (checkpoint === undefined) return decodeCheckpoint(owner, state, state.engine.checkpoint())
  return requireRustRuntime().coreJsGlue("sessionHooks", ["retainedSnapshot", state, checkpoint]) as AgentSessionSnapshot
}

export function retainedCheckpoint(owner: AgentSession, state: SessionState): AgentSessionSnapshot | undefined {
  if (typeof state.checkpoint === "string") state.checkpoint = decodeCheckpoint(owner, state, state.checkpoint)
  return state.checkpoint
}

function decodeCheckpoint(owner: AgentSession, state: SessionState, encoded: string): AgentSessionSnapshot {
  const contents = JSON.parse(encoded) as Pick<AgentSessionSnapshot, "history" | "memory"> & { memoryBindingId?: string }
  const skillCatalog = state.hasSkills ? owner.skills : undefined
  const activated = skillCatalog === undefined ? undefined
    : sessionActivationSnapshot({ skillCatalog, pendingSkillActivations: state.pendingSkills })
  const layout = sessionBinding<{ version: 1; skills: boolean }>({ snapshot: { activated: activated?.length } })
  return deepFreeze({
    version: layout.version, conversationId: owner.conversationId, agentId: owner.definition.id,
    ...contents,
    ...(layout.skills ? { skills: { activated: activated! } } : {}),
  })
}

export function detachedMemory(owner: AgentSession, state: SessionState): AgentMemory | undefined {
  const checkpoint = retainedCheckpoint(owner, state)
  if (checkpoint === undefined) return undefined
  return state.closedMemory ??= AgentMemory.fromSnapshot(checkpoint.memory, owner.definition.memory)
}
