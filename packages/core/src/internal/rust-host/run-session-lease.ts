import { sessionFlow } from "./session-flow.ts"
import { waitForHost } from "./run-host-executor.ts"
import { expireFreeSession, expireReleaseActive, expireReleaseEffects, expireUnregister, type SessionState } from "./run-leases.ts"
export type { SessionState } from "./run-leases.ts"
import { sessionActivationSnapshot } from "./agent-session-hooks.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { hostError, type RunBinding, sessionBinding, sessionDiagnostics, sessionProfile } from "./session-bindings.ts"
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

function leaseHost() {
  return { states, observerRuns, historyExposed, memoryExposed, closed, end, sessionProfile,
    expireFreeSession, waitForHost, sessionDiagnostics, hostError, sessionActivationSnapshot, sessionBinding, AgentMemory,
    abortAndDrain(active: NonNullable<SessionState["active"]>, reason: unknown) {
      active.controller.abort(reason)
      return active.done.then(() => {}, () => {})
    },
    storeCheckpoint(state: SessionState) {
      const checkpoint = state.engine.closedCheckpoint()
      state.checkpoint = checkpoint.slice(1)
      state.detachedUnanswered = checkpoint[0] === "1"
    },
    project(owner: AgentSession, version: number, contents: object, extra?: object) {
      return deepFreeze({ version, conversationId: owner.conversationId, agentId: owner.definition.id, ...contents, ...extra })
    },
  }
}

export function resetExperimentalSession(owner: AgentSession): void { sessionFlow(leaseHost, "reset", owner) }
export function cancelOwnedSession(owner: AgentSession, reason?: unknown): Promise<void> | undefined {
  return sessionFlow(leaseHost, "cancel", owner, reason)
}
export function closeExperimentalSession(owner: AgentSession): Promise<void> | undefined {
  return sessionFlow(leaseHost, "close", owner)
}
export function trackSessionObserver(owner: AgentSession, observer: AgentInvocationOptions["onEvent"], result: Promise<AgentResponse>): Promise<AgentResponse> {
  return sessionFlow(leaseHost, "observe", owner, observer, result)
}
export function experimentalSessionIdle(owner: AgentSession, signal?: AbortSignal): Promise<void> | undefined {
  return sessionFlow(leaseHost, "idle", owner, signal)
}
export function experimentalSessionOutcome(owner: AgentSession): AgentResponse["outcome"] | undefined {
  return states.get(owner)?.outcome
}
export function experimentalSessionRunning(owner: AgentSession): boolean | undefined {
  return sessionFlow(leaseHost, "running", owner)
}
export function experimentalSessionSnapshot(owner: AgentSession): AgentSessionSnapshot | undefined {
  return sessionFlow(leaseHost, "checkpoint", owner)
}
export function retainedCheckpoint(owner: AgentSession, state: SessionState): AgentSessionSnapshot | undefined {
  return sessionFlow(leaseHost, "retained", owner, state)
}
export function detachedMemory(owner: AgentSession, state: SessionState): AgentMemory | undefined {
  return sessionFlow(leaseHost, "detached", owner, state)
}
