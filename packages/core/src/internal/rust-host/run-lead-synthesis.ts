import { runStamp } from "./run-engine-model.ts"
import { advanceJoin, endJoin, confirmJoin } from "./run-team-ports.ts"
import { sessionFlow } from "./session-flow.ts"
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

type Call = <T>(key: string, ...args: unknown[]) => T

function joinHost() {
  return {
    advanceJoin, endJoin, confirmJoin,
    message: (error: Error) => "" + error.message,
    open(engine: JoinEngine, lead: AgentSession, open: string) {
      return JSON.parse(engine.advanceLeadJoin(JSON.stringify({ open, stamp: runStamp(), running: lead.isRunning })))
    },
    methods(call: Call) {
      return {
        pending: () => call<Promise<unknown> | undefined>("pending"),
        observeWake(pending: Promise<AgentResponse>) { call("observe", pending) },
        run(first: () => Promise<AgentResponse>, options: AgentInvocationOptions | undefined) {
          return call<Promise<AgentResponse>>("run", first, options)
        },
        whenQuiet(signal?: AbortSignal) { return call<Promise<void>>("quiet", signal) },
      }
    },
  }
}

export function leadSynthesis(engine: JoinEngine, lead: AgentSession,
  capabilities: LeadJoinCapabilities): ReturnType<ReturnType<typeof joinHost>["methods"]> {
  return sessionFlow(joinHost, "synthesis", engine, lead, capabilities)
}
