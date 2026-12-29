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

import type { AgentSession } from "../../agent/define/session.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

type Fields = { base: string; sections: string }
const grants = new Map<number, Fields>()
const empty = () => ({})

function instructions(mask: number) {
  let plan = grants.get(mask)
  if (!plan) {
    plan = sessionFlow<Fields>(empty, "instructionPlan", mask)
    grants.set(mask, plan)
  }
  return plan
}

export function sessionSystemInstructions(input: SessionInstructionInput, additional?: string): string {
  const { definition, skills, team } = input
  const plan = instructions(Number(skills !== undefined) | Number(team !== undefined) << 1
    | Number(additional !== undefined) << 2)
  let base = definition.instructions
  if (plan.base === "render") base = renderSkillCatalog(base, skills!.summaries(), definition.skillOptions)
  if (plan.sections === "team") {
    const value = team!.team.instructionsFor(team!.name ?? definition.id)
    return agentPolicy("composeInstructions", [base, `${value}`, additional])
  }
  if (plan.sections === "overlay") return agentPolicy("appendInstructions", [base, additional])
  return base
}

// Keep caller text in JS. A UTF-8 round trip through the binding would replace lone surrogates.
export function renderSession(owner: AgentSession, profile: { mode: string }, extra: string | undefined,
  source: string) {
  const { definition } = owner
  const managed = source === "managed"
  const base = source === "owner" ? owner.systemInstructions(extra) : sessionSystemInstructions({
    definition, skills: managed ? owner.skills : undefined, team: undefined,
  })
  const { commentary } = definition
  const policy = requireRustRuntime().composeSessionSystem("", profile.mode,
    typeof commentary === "string" ? commentary : "", undefined)
  const head = source === "owner" || extra == null ? base : base.concat("\n\n", extra)
  if (!policy) return head
  return head === "" ? policy : head.concat("\n\n", policy)
}
