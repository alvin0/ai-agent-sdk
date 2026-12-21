import { agentGlue } from "../../agent/mode/glue.ts"
import type { AgentTeam } from "../../agent/team/team.ts"
import type { AgentTeamOptions } from "../../agent/team/types.ts"
import { teamDeliveryConfig } from "./run-team-delivery-config.ts"

const pending = new WeakMap<object, AgentTeamOptions>()
type Attachment = Parameters<AgentTeam["attach"]>
const attachments = new WeakMap<object, Map<string, Attachment>>()
const receivers = new WeakMap<object, object>()

export function receiverOptions(team: AgentTeam) {
  const config = pending.get(team)
  return config === undefined ? undefined : teamDeliveryConfig(config)
}

export function managedReceiver(team: AgentTeam, methods: object) {
  const sessions = attachments.get(team)
  if (sessions !== undefined) {
    for (const [session, options] of sessions.values()) Reflect.apply(Reflect.get(methods, "attach"), methods, [session, options])
    attachments.delete(team)
  }
  pending.delete(team)
  receivers.set(team, methods)
}

// Preserve overrides on caller-owned teams, including calls through super.
export function teamReceiver(operation: string, args: readonly unknown[], host: object): unknown {
  const [method, value] = args
  const owner = value as object
  const receiver = receivers.get(owner)
  if (receiver !== undefined && typeof method === "string" && Object.hasOwn(receiver, method)) {
    return Reflect.apply(Reflect.get(receiver, method), receiver, args.slice(2))
  }
  return agentGlue(operation, args, Object.assign(host, { pending, attachments }))
}
