import { queueBindings } from "./run-team-setup-batch.ts"
import { agentPolicy } from "./agent-policy.ts"
import { validateTeamText } from "../../agent/team/validation-bridge.ts"
import type { AgentTeam } from "../../agent/team/team.ts"
import type { AgentTeamOptions } from "../../agent/team/types.ts"

type Delivery = Pick<AgentTeamOptions, "waitTimeoutMs" | "minWaitTimeoutMs" | "maxMessages" | "maxMailboxBytes" |
  "mailboxOverflow" | "maxMembers" | "maxMetadataBytes" | "maxLinkedResultBytes" | "operationTimeoutMs">

export function teamDeliveryConfig(team: AgentTeamOptions | AgentTeam | undefined): {
  id?: string | undefined
  messageByteLimit?: number | undefined
  delivery?: Delivery
  observer?: AgentTeamOptions["onEvent"]
  agentObserver?: AgentTeamOptions["onAgentEvent"]
  observerTimeoutMs?: number | undefined
  disposeTimeoutMs?: number | undefined
} | undefined {
  if (team === undefined) return queueBindings().absentDelivery
  const prototype = team == null ? undefined : Object.getPrototypeOf(team)
  const plain = prototype === Object.prototype || prototype === null
  const options: Record<string, unknown> = { ...team }
  const entries = Object.entries(options).map(([key, value]) => [
    key, value === null ? "null" : typeof value,
    typeof value === "string" || typeof value === "number" ? value : null,
  ])
  const binding = agentPolicy<{
    text: string | null; label: string; limit: number
    fields: [string, string][]; delivery: string[]
  } | null>("teamPortDelivery", {
    plain, entries,
  })
  if (binding === null) return undefined
  const fields = binding.fields.map(([out, key]) => [out, options[key]])
  return {
    id: binding.text === null ? undefined : validateTeamText(options[binding.text], binding.label, binding.limit),
    ...Object.fromEntries(fields),
    delivery: Object.fromEntries(binding.delivery.map(key => [key, options[key]])),
  }
}
