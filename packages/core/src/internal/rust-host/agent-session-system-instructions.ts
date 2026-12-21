import { agentPolicy } from "./agent-policy.ts"
import { renderSkillCatalog, type SkillCatalog } from "../../agent/skill/index.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"
import type { AgentSessionOptions } from "../../agent/session-contract.ts"
import { instructionBase, instructionSections } from "./run-entry.ts"

interface SessionInstructionInput {
  readonly definition: AgentDefinition
  readonly skills: SkillCatalog | undefined
  readonly team: AgentSessionOptions["team"]
}

/** Evaluate the live catalog and team capabilities once, in public read order.
 * The compiled Rust plan selects the callbacks and Rust joins all sections. */
export function sessionSystemInstructions(input: SessionInstructionInput, additional?: string): string {
  const { definition, skills, team } = input
  const base = instructionBase(skills !== undefined) === "render"
    ? renderSkillCatalog(definition.instructions, skills!.summaries(), definition.skillOptions)
    : definition.instructions
  switch (instructionSections(team !== undefined, additional !== undefined)) {
    case "direct": return base
    case "overlay": return agentPolicy("appendInstructions", [base, additional])
    case "team": {
      const instructions = team!.team.instructionsFor(team!.name ?? definition.id)
      return agentPolicy("composeInstructions", [base, `${instructions}`, additional])
    }
  }
}
