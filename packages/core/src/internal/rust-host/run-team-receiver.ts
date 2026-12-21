import { agentGlue } from "../../agent/mode/glue.ts"
import type { AgentTeam } from "../../agent/team/team.ts"
import type { AgentTeamOptions } from "../../agent/team/types.ts"
import { teamDeliveryConfig } from "./run-team-delivery-config.ts"

const pending = new WeakMap<object, AgentTeamOptions>()
type Attachment = Parameters<AgentTeam["attach"]>
const attachments = new WeakMap<object, Map<string, Attachment>>()
const receivers = new WeakMap<object, object>()

export function receiverHandles() {
  return { pending, attachments, receivers, teamDeliveryConfig }
}

export function teamReceiver(operation: string, args: readonly unknown[], host: object): unknown {
  return agentGlue(operation, args, Object.assign(host, { pending, attachments, receivers }))
}
