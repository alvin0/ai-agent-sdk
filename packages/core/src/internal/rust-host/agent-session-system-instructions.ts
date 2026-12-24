import { agentPolicy } from "./agent-policy.ts"
import { renderSkillCatalog, type SkillCatalog } from "../../agent/skill/index.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"
import type { AgentSessionOptions } from "../../agent/define/session-contract.ts"
import { sessionFlow } from "./session-flow.ts"

interface SessionInstructionInput {
  readonly definition: AgentDefinition
  readonly skills: SkillCatalog | undefined
  readonly team: AgentSessionOptions["team"]
}

const host = () => ({ renderSkillCatalog, agentPolicy, interpolate: (value: unknown) => `${value}` })

export function sessionSystemInstructions(input: SessionInstructionInput, additional?: string): string {
  return sessionFlow(host, "instructions", input, additional)
}
