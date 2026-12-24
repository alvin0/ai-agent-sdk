import { effectReceipt } from "./run-effect-binding.ts"
import { toolPolicyRegistrations, toolRegistrations } from './run-registrations.ts'
import { sessionHooks } from './run-hook-facts.ts'
import { runStamp } from './run-engine-model.ts'
import { sessionProfile } from './session-bindings.ts'
import { hookTiming } from './run-hook-timing.ts'
import { contextRegistrations } from './run-context-section.ts'
import { imagePlaceholderHandle } from '../../agent/history/image-retention.ts'
import type { AgentSession } from '../../agent/define/session.ts'
import type { ToolDefinition } from '../../agent/tool/definition.ts'
import type { CapturedState, ownedSessionBroker, maintenanceConfig, managedSkills } from './run-engine-session.ts'
export function sessionConfig(owner: AgentSession, tools: readonly ToolDefinition[],
  broker: typeof ownedSessionBroker, maintenance: typeof maintenanceConfig, skills: typeof managedSkills,
  state?: CapturedState) {
  return effectReceipt<Pick<ReturnType<typeof sessionProfile>["execution"],
    "maxTurns">>("sessionConfig", { owner, tools, state, host: {
    sessionProfile, broker, maintenance, skills, runStamp, toolRegistrations,
    toolPolicyRegistrations, sessionHooks, hookTiming, contextRegistrations, imagePlaceholderHandle,
  } })
}
