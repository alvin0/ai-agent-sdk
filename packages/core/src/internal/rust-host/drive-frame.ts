import { TerminalFacts as Fact } from "./run-guard-limits.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentResponse } from "../../agent/define/session-contract.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { freezePacket } from "./freeze-packet.ts"
import { end, flow } from "./run-engine-session.ts"
import type { RunEffects, TerminalPublication } from "./run-commands.ts"
import { expireReleaseActive, expireReleaseEffects, type SessionState } from "./run-leases.ts"
import type { RunBinding } from "./session-bindings.ts"

type Success = RunBinding["success"]
type Report = AgentResponse["report"]
type Problem = { cause: unknown }
type Interrupted = Problem & { report: Report }
type Failure = { end?: "error"; brand?: ErrorConstructor }
type Action = "answer" | "failure" | "release" | "close"
type Grant = { action: Action; stopped: string; retain: boolean }
type Delivery = TerminalPublication & { hookAborted?: boolean }
type Work = () => Promise<TerminalPublication>
interface Frame {
  state: SessionState
  effects: RunEffects
  signal: AbortSignal
  success: Success
  terminal?: AgentResponse | { report: Report }
  cleanup: "report" | "propagate"
}

const outcomes = new Map<number, Grant>()

function disposition(bits: number) {
  let plan = outcomes.get(bits)
  if (!plan) {
    plan = JSON.parse(flow<string>("terminal", bits)) as Grant
    outcomes.set(bits, plan)
  }
  return plan
}

function reported(cause: unknown, report: Report) {
  return flow<Error>("reportCause", cause, report)
}

function publish(frame: Frame, { response, failure, hookAborted }: Delivery) {
  const { state, effects, signal, success } = frame
  const terminal = frame.terminal = freezePacket(response)
  frame.cleanup = success.published
  if (failure != null) throw flow("publicationError", failure, terminal, effects.errors)
  if (disposition(hookAborted ? Fact.hookAborted : 0).retain) state.outcome = terminal.outcome
  if (signal.aborted) {
    const { cause, report } = flow<Interrupted>("interrupted", hookAborted, signal, terminal.report)
    frame.terminal = { report }
    throw success.aborted === "report" ? reported(cause, report) : cause
  }
}

function complete(frame: Frame, failed?: Problem, release?: Problem, close?: Problem) {
  const plan = disposition((failed ? Fact.failed : 0) | (release ? Fact.release : 0) | (close ? Fact.close : 0))
  try {
    if (plan.action === "answer") return frame.terminal as AgentResponse
    if (plan.action === "failure") throw failed!.cause
    const { cause } = plan.action === "close" ? close! : release!
    throw frame.cleanup === "report" ? reported(cause, frame.terminal!.report) : cause
  } finally {
    frame.state.active?.controller.abort(new Error(plan.stopped))
    expireReleaseActive(frame.state)
  }
}

function onFailure(cause: unknown, frame: Frame) {
  const args = ["sessionFailure", cause, diagnosticErrorCode, frame.success.caller, frame.terminal !== undefined]
  return requireRustRuntime().coreJsGlue("diagnosticError", args) as Failure
}

// The handler after each await is the former drive reaction. Keep synchronous throws on the same stack.
// The lifecycle can install a report on the original error, so read it only after the end notification.
export async function finishDrive(owner: AgentSession, state: SessionState, effects: RunEffects, signal: AbortSignal,
  success: Success, run: Work, settled?: () => Promise<void>) {
  const frame: Frame = { state, effects, signal, success, cleanup: success.pending }
  let failed: Problem | undefined
  try {
    const result = await run()
    if (settled !== undefined) await settled()
    publish(frame, result)
  } catch (cause) {
    try {
      const plan = onFailure(cause, frame)
      if (plan.end) await end(owner, state, plan.end)
      failed = diagnose(cause, plan)
    } catch (error) { failed = { cause: error } }
  }
  let release: Problem | undefined
  try {
    if (success.lease === "close") await end(owner, state, "close")
  } catch (cause) { release = { cause } }
  let close: Problem | undefined
  try {
    expireReleaseEffects(state)
    await effects.close()
  } catch (cause) { close = { cause } }
  return complete(frame, failed, release, close)
}

function diagnose(cause: unknown, { brand }: Failure): Problem {
  if (brand && cause instanceof brand && "report" in cause) return { cause: reported(cause, cause.report as Report) }
  return { cause }
}
