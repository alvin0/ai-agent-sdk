import { runStamp } from "./run-engine-model.ts"
import { advanceJoin, endJoin, confirmJoin } from "./run-team-ports.ts"
import { performWire } from "./host-executor.ts"
import type { JoinEngine } from "./run-ports.ts"
import type { ProgressAction } from "./run-team-progress.ts"
import type { TeamTimelineEvent } from "../../agent/team/team-timeline.ts"
import type { AgentInvocationOptions, AgentResponse, AgentSession } from "../../agent/define/session.ts"


export type { JoinEngine } from "./run-ports.ts"

export interface LeadJoinCapabilities {
  wait(members: readonly number[], signal?: AbortSignal): Promise<void>
  publish(event: TeamTimelineEvent): void
  progress(actions: readonly ProgressAction[] | undefined): void
  cancel(members: readonly number[], reason: unknown): Promise<void>
  ready(member: number): void
  forget(member: number): void
  leadInvocation(options?: AgentInvocationOptions): AgentInvocationOptions | undefined
  wakeLead(): void
  join(pending: Promise<unknown>, signal?: AbortSignal): Promise<void>
}

/** Perform the wait or next lead run reserved by the Rust coordinator. */
export function leadSynthesis(engine: JoinEngine, lead: AgentSession, capabilities: LeadJoinCapabilities) {
  let active: Promise<unknown> | undefined
  let interim: Promise<AgentResponse> | undefined

  type Ticket = { invocation: number; invalid: string; synthesis?: string; cause?: unknown }
  async function finish(ticket: Ticket, failure?: { reason: unknown }, timeout = false) {
    const { invocation, synthesis, cause } = ticket
    const closing = endJoin(engine, capabilities, invocation, timeout, failure !== undefined, synthesis)
    const error = closing.error === undefined ? undefined : new Error(closing.error, { cause })
    if (closing.cancel) {
      await capabilities.cancel(closing.members, { wrapped: error, original: failure?.reason }[closing.cancel])
      confirmJoin(engine, capabilities, invocation)
    }
    if (error) throw error
  }

  async function drive(ticket: Ticket, latest?: AgentResponse, options?: AgentInvocationOptions) {
    const signal = options?.signal
    let wake: number | undefined, deadline: AbortSignal | undefined
    const ports = {
      take() {
        const current = interim!
        interim = undefined
        return current
      },
      idle: () => lead.whenIdle(signal),
      wait: (members: number[], active?: AbortSignal) => capabilities.wait(members, active),
      wake: () => lead.runPending(options),
    }
    for (;;) {
      signal?.throwIfAborted()
      const { step } = advanceJoin(engine, capabilities, ticket.invocation, wake, lead.isRunning)
      const { action, timeoutMs } = step
      if (action?.op === "finish") return latest
      if (action?.op === "throw") throw new Error(step.message)
      if (action?.op !== "callUser") throw new TypeError(ticket.invalid)
      const timer = timeoutMs === undefined ? undefined : deadline ??= AbortSignal.timeout(timeoutMs)
      if (step.signal) action.args.push(signal && timer ? AbortSignal.any([signal, timer]) : timer ?? signal)
      try {
        const value = await performWire<Promise<AgentResponse | void>>(action, ports)
        if (step.save) latest = value as AgentResponse
      } catch (reason) {
        if (step.caller) signal?.throwIfAborted()
        const reply = timer?.aborted && reason === timer.reason ? step.deadline : step.rejected
        await performWire<Promise<void>>(reply!, {
          original: reason, expire: () => finish(ticket, { reason }, true),
          get synthesis() {
            ticket.synthesis = reason instanceof Error ? "" + reason.message : String(reason)
            ticket.cause = reason
            return reason
          },
        })
      }
      wake = step.ticket
    }
  }

  async function run(
    ticket: Ticket, first: () => Promise<AgentResponse>, options: AgentInvocationOptions | undefined,
  ): Promise<AgentResponse> {
    let failure: { reason: unknown } | undefined
    try {
      const response = await first()
      return (await drive(ticket, response, options))!
    } catch (reason) {
      failure = { reason }
      throw reason
    } finally {
      await finish(ticket, failure)
    }
  }

  async function quiet(ticket: Ticket, signal?: AbortSignal): Promise<void> {
    try {
      await drive(ticket, undefined, capabilities.leadInvocation(signal === undefined ? undefined : { signal }))
    } finally {
      await finish(ticket)
    }
  }

  function retain<T>(pending: Promise<T>): Promise<T> {
    active = pending
    const release = () => {
      if (active === pending) {
        active = undefined
        interim = undefined
      }
    }
    void pending.then(release, release)
    return pending
  }

  function open(action: "run" | "observe" | "quiet") {
    return JSON.parse(engine.advanceLeadJoin(JSON.stringify({
      open: action, stamp: runStamp(), running: lead.isRunning,
    })))
  }

  return {
    pending: () => active,
    observeWake(pending: Promise<AgentResponse>) {
      const receipt = open("observe") as { retain: boolean }
      if (receipt.retain) interim = pending
    },
    run(first: () => Promise<AgentResponse>, options: AgentInvocationOptions | undefined) {
      try {
        const ticket = open("run") as { kind: "busy"; message: string } | Ticket & { kind: "start" }
        if (ticket.kind === "busy") return Promise.reject(new Error(ticket.message))
        return retain(run(ticket, first, options))
      } catch (error) { return Promise.reject(error) }
    },
    whenQuiet(signal?: AbortSignal) {
      try {
        signal?.throwIfAborted()
        const ticket = open("quiet") as { kind: "join" } | Ticket & { kind: "start" }
        if (ticket.kind === "join") return capabilities.join(active!, signal)
        return retain(quiet(ticket, signal))
      } catch (error) { return Promise.reject(error) }
    },
  }
}
