import { sessionBinding } from "./session-bindings.ts"
import { agentPolicy } from "./agent-policy.ts"
import type { AgentTeam } from '../../agent/team/team.ts'
import type { TeamEngine } from './run-ports.ts'
import { decodeTeamControls, startControl } from './run-team-catalog.ts'
import type { TeamControlKind } from './run-team-catalog.ts'
import type { JsonValue } from '../../primitives/index.ts'
export type Wait = (targets: readonly number[], timing: number | null, signal: AbortSignal) => Promise<void
  | ControlWake>
type UserWait = NonNullable<Parameters<AgentTeam['toolsFor']>[2]>
type Run = (member: number, tool: TeamControlKind, args: unknown, signal: AbortSignal, wait: Wait,
  full?: boolean) => Promise<JsonValue>
function grant(access?: string) {
  return agentPolicy<{ full: boolean; reporting: boolean }>("teamPortFacadeGrant", { access })
}
export function controlGrants(engine: TeamEngine, address: (name: string, catalog?: boolean) => number, local: Wait,
  external: (callback: UserWait) => Wait,
  run: Run, attached: (id: number) => boolean, parser: () => Parameters<typeof decodeTeamControls>[3]) {
  const issued = new WeakSet<object>()
  const toolsFor: AgentTeam['toolsFor'] = (sender, access, whenIdle) => {
    const member = address(sender, true)
    const wait = whenIdle === undefined ? local : external(whenIdle)
    const { full } = grant(access)
    const tools = decodeTeamControls(engine.controlCatalog(member, full), (tool, args, signal) => run(
      address(sender), tool, args, signal, wait, full))
    for (const tool of tools) issued.add(tool)
    return tools
  }
  const sessionTools = (sender: string, access?: 'full' | 'reporting') => {
    const member = address(sender)
    return decodeTeamControls(engine.controlCatalog(member, undefined, grant(access).reporting),
      (tool, args, signal) => run(member, tool, args, signal, local))
  }
  const collaborationTools = (sender: string, access?: 'full' | 'reporting') => {
    const member = address(sender)
    return decodeTeamControls(engine.controlCatalog(member, undefined, grant(access).reporting),
      async (tool, args, signal) => {
      agentPolicy("teamPortFacadeAttached", { member, attached: attached(member) })
      return run(member, tool, args, signal, local)
    }, undefined, parser())
  }
  return { toolsFor, sessionTools, collaborationTools, issued }
}
import { runCallbacks, type Boundary } from "./host-callbacks.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { teamError, type TeamFault } from "./run-team-error.ts"
import { runStamp } from "./run-engine-effects.ts"

export type ControlWake = "interrupted" | "timedOut"
export type ControlStep = Boundary<JsonValue, TeamFault>
export function teamControlEffects(engine: TeamEngine, publish: (encoded: string) => ControlStep,
  cancel?: (member: number) => Promise<void>,
  prepare?: (targets: readonly number[], signal: AbortSignal) => Promise<void>): Run {
  return (member, tool, args, signal, wait, publicTools) => {
    try {
      const entry = signal.aborted ? sessionBinding<{ kind: "abort" | "recordAbort" }>({
        operation: { cancelled: { tool } },
      }).kind : undefined
      if (entry === "abort") signal.throwIfAborted()
      const packet = publish(startControl(engine, member, args, JSON.stringify({
        tool, public: publicTools, arguments: args, aborted: entry === "recordAbort" || undefined, stamp: runStamp(),
      })))
      if (entry === "recordAbort") signal.throwIfAborted()
      return runCallbacks(packet, signal, {
        cancel: cancel ?? (() => { throw new Error(queueBindings().missing.cancel) }),
        prepare: prepare ?? (() => { throw new Error(queueBindings().missing.setup) }), wait,
      }, receipt => publish(engine.resumeControl(member, JSON.stringify({ ...receipt, stamp: runStamp() }))), teamError)
    } catch (error) { return Promise.reject(error) }
  }
}
