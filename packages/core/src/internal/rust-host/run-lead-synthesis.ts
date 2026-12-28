import { runStamp } from "./run-engine-model.ts"
import { advanceJoin, endJoin, confirmJoin } from "./run-team-ports.ts"
import { sessionFlow } from "./session-flow.ts"
import type { JoinEngine } from "./run-ports.ts"
import type { ProgressAction } from "./run-team-progress.ts"
import type { LocalWakes } from "./run-team-wire.ts"
import type { TeamTimelineEvent } from "../../agent/team/team-timeline.ts"
import type { AgentResponse, AgentSession } from "../../agent/define/session.ts"


export type { JoinEngine } from "./run-ports.ts"

export interface LeadJoinCapabilities {
  sender: { hostSends(): boolean }
  wait(members: readonly number[], signal?: AbortSignal): Promise<void>
  publish(event: TeamTimelineEvent): void
  progress(actions: readonly ProgressAction[] | undefined): void
  mail(packet: LocalWakes): void
  cancel(members: readonly number[], reason: unknown): Promise<void>
  cancelLead(reason: unknown): Promise<void> | undefined
  ready(member: number): void
  forget(member: number): void
  wakeRun(signal?: AbortSignal): Promise<AgentResponse>
  wakeLead(): void
  join(pending: Promise<unknown>, signal?: AbortSignal): Promise<void>
}

type Call = <T>(key: string, ...args: unknown[]) => T

type JoinState = { engine: JoinEngine; lead: AgentSession }

function joinHost() {
  return {
    advanceJoin, endJoin, confirmJoin,
    message: (error: unknown) => error instanceof Error ? error.message : String(error),
    open({ engine, lead }: JoinState, open: string, sinks?: LeadJoinCapabilities, failure?: string) {
      const intercept = sinks?.sender.hostSends()
      const command = { open, failure, stamp: runStamp(), running: lead.isRunning, intercept }
      return JSON.parse(engine.advanceLeadJoin(JSON.stringify(command)))
    },
    methods(call: Call) {
      return {
        pending: () => call<Promise<unknown> | undefined>("pending"),
        observeWake(pending: Promise<AgentResponse>) { call("observe", pending) },
        failWake(message: string) { call("failed", message) },
        run(first: () => Promise<AgentResponse>, signal?: AbortSignal) {
          return call<Promise<AgentResponse>>("run", first, signal)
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
