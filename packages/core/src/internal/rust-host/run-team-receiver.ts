import { agentGlue } from "../../agent/mode/glue.ts"
import type { AgentTeam } from "../../agent/team/team.ts"
import type { AgentTeamOptions } from "../../agent/team/types.ts"
import { teamDeliveryConfig } from "./run-team-delivery-config.ts"

const pending = new WeakMap<object, AgentTeamOptions>()
type Attachment = Parameters<AgentTeam["attach"]>
const attachments = new WeakMap<object, Map<string, Attachment>>()
const receivers = new WeakMap<object, object>()

interface Replaceable { sendMessage: unknown; cancel: unknown }
interface OwnMethods { surface: Replaceable; hosted: boolean; hostSends(): boolean; hostCancels(): boolean }

/** The application can replace `sendMessage` and `cancel` of its team at any time. */
function ownMethods(live: OwnMethods, surface: Replaceable, plan: { customDelivery: boolean; customCancel: boolean }) {
  const { sendMessage, cancel } = surface
  Object.assign(live, { surface, hosted: plan.customDelivery,
    hostSends: () => live.hosted ||= surface.sendMessage !== sendMessage,
    hostCancels: () => plan.customCancel || surface.cancel !== cancel })
}

export function receiverHandles() {
  return { pending, attachments, receivers, teamDeliveryConfig, ownMethods }
}

export function teamReceiver(operation: string, args: readonly unknown[], host: object): unknown {
  return agentGlue(operation, args, Object.assign(host, { pending, attachments, receivers }))
}
