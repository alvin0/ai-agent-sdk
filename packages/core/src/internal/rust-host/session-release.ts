import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentInvocationOptions, AgentResponse, AgentSessionOptions } from "../../agent/define/session-contract.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { waitForHost } from "./run-host-executor.ts"
import { expireFreeSession, type SessionState } from "./run-leases.ts"
import { hostError, sessionBinding, sessionDiagnostics, sessionProfile } from "./session-bindings.ts"
import { attachTeamSession, closed, end, exposeTeamSessionOptions, flow, historyExposed, memoryExposed, observerRuns,
  states } from "./run-engine-session.ts"

type Release = "cancel" | "reset" | "close"
type Route = "released" | "busy" | "cancel" | "reset" | "join" | "finish"
const ignore = () => {}

export function trackSessionObserver(owner: AgentSession, observer: AgentInvocationOptions["onEvent"],
  result: Promise<AgentResponse>): Promise<AgentResponse> {
  if (observer === undefined) return result
  const action = sessionBinding<string>({ observer: [true, observerRuns.has(owner)] })
  if (action === "reuse") return result
  const pending = result.finally(() => { observerRuns.delete(owner) })
  observerRuns.set(owner, pending)
  return pending
}

export function experimentalSessionRunning(owner: AgentSession): boolean | undefined {
  if (observerRuns.has(owner)) return true
  const state = states.get(owner)
  return state && state.active !== undefined
}

export function experimentalSessionIdle(owner: AgentSession, signal?: AbortSignal): Promise<void> | undefined {
  const done = observerRuns.get(owner) ?? states.get(owner)?.active?.done
  const { key } = sessionBinding<{ key: string }>({ availability: {
    pending: done !== undefined, signal: signal !== undefined, aborted: signal?.aborted === true,
  } })
  if (key === "inactive") return
  if (key === "reject") return Promise.reject(signal!.reason)
  return waitForHost(done!, signal, undefined, undefined, true)
}

function seal(owner: AgentSession, state: SessionState, closing: boolean) {
  state.sealed = true
  if (sessionProfile(owner).retained && state.history) state.retainedImages = state.history.imageRetentionSnapshot()
  const checkpoint = state.engine.closedCheckpoint()
  state.checkpoint = checkpoint.slice(1)
  state.detachedUnanswered = checkpoint[0] === "1"
  expireFreeSession(state)
  flow("releaseHandle", state, closing)
}

function resetLease(owner: AgentSession, state: SessionState) {
  const pending = end(owner, state, "reset")
  const finish = () => seal(owner, state, false)
  if (state.team || !pending) finish()
  if (pending) {
    const ended = state.team ? ignore : finish
    pending.then(ended, ended)
  }
  states.delete(owner)
  historyExposed.delete(owner)
  memoryExposed.delete(owner)
}

function notifyClose(owner: AgentSession, state: SessionState) {
  const pending = end(owner, state, "close")
  if (!pending) {
    seal(owner, state, true)
    return
  }
  state.closing = pending.finally(() => seal(owner, state, true))
  return state.closing
}

function release(owner: AgentSession, kind: Release, reason?: unknown) {
  if (kind === "close" && !experimentalSessionRunning(owner)) closed.add(owner)
  const state = states.get(owner)
  if (!state) return
  const { active, sealed, closing } = state
  const release = { kind, sealed: !!sealed, closing: closing !== undefined, active: active !== undefined,
    observer: observerRuns.has(owner) }
  const packet = JSON.stringify({ purpose: { release }, nodes: [] })
  const { key } = JSON.parse(requireRustRuntime().admitSessionEntry(packet)) as { key: Route }
  if (key === "busy" && kind === "reset") throw hostError(sessionDiagnostics().reset)
  return performRelease(owner, state, key, reason)
}

function performRelease(owner: AgentSession, state: SessionState, key: Route, reason: unknown) {
  const { active, closing } = state
  switch (key) {
    case "released": return
    case "join": return closing
    case "busy": return Promise.reject(hostError(sessionDiagnostics().close))
    case "cancel":
      active!.controller.abort(reason)
      return active!.done.then(ignore, ignore)
    case "reset": resetLease(owner, state); return
    case "finish": return notifyClose(owner, state)
  }
}

export function cancelOwnedSession(owner: AgentSession, reason?: unknown): Promise<void> | undefined {
  return release(owner, "cancel", reason)
}

export function closeExperimentalSession(owner: AgentSession): Promise<void> | undefined {
  return release(owner, "close")
}

export function resetExperimentalSession(owner: AgentSession, renew: () => void): void {
  const state = states.get(owner) as (SessionState & { admit: Parameters<typeof attachTeamSession>[1] }) | undefined
  const exposed: AgentSessionOptions["team"] = owner.options?.team
  const managed = state?.managedConfiguration
  release(owner, "reset")
  renew()
  if (managed === undefined) return
  Object.defineProperty(owner, "options", { value: managed })
  attachTeamSession(owner, state!.admit)
  const { team, name, instructions } = exposed!
  exposeTeamSessionOptions(owner, team, name!, instructions!)
}
