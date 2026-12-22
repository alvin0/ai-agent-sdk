import { toolFlow } from "./tool-host-contract.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { isGeneratedControl } from "../../agent/tool/generated-control.ts"
import type { ProgramGrant, ExperimentalProgramGrant } from "../../agent/tool/nested.ts"
import { grantConstraints, inheritedHidden, inheritedScope, sourceOfTool, usesDefaultProgramSource } from "../../agent/tool/program-grant.ts"
import { entrySnapshot } from "./entry-snapshot.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

import { captureInterceptor } from "./tool-capture.ts"

const layout = {
  tagFunctions: true,
  elementCapture: new Map([["interceptors", captureInterceptor]]),
  opaque: new Set(["registry", "tools", "history", "approvals", "logger", "accounting", "spillStore", "signal", "userInput"]),
  shallow: new Set(["interceptors"]),
  receivers: new Set(["hooks", "contextSections"]),
  descriptors: new Set<PropertyKey>(["allow", grantConstraints, inheritedHidden]),
  symbols: [inheritedHidden, grantConstraints],
  brands: [inheritedScope, usesDefaultProgramSource],
}
export interface Admission {
  programs?: import("../../primitives/index.ts").JsonObject
  error?: { name: "RangeError" | "TypeError"; message: string }
  mode: "basic" | "deep" | "deep-human-in-loop"
  execution: {
    config: { maxParallel: number; maxToolResultBytes: number; useToolScheduler: true }
    deadlines: { totalMs?: number; idleMs?: number }
    requestBytes: number; measure: boolean; report: boolean; exact: boolean
    inline: boolean; invalid: string
    selfCheck: boolean; interactive: boolean; commentary: boolean
  }
  ask: boolean
  instructions?: string
  system?: string
  forcedSystem?: string
  structured: boolean
  overrideBounds?: { maxSteps: number }
}
export function captureTurn(input: import("../../agent/loop/turn/types.ts").RunTurnOptions | import("../../agent/mode/run-agent.ts").RunAgentOptions, purpose: "Turn" | "Agent") {
  return entrySnapshot(input, purpose, layout)
}
export function admitEntry<T extends object>(input: T, purpose: "Turn" | "Agent" | "Grants" | "Programs") {
  const { value, packet } = entrySnapshot(input, purpose, layout)
  const action = JSON.parse(requireRustRuntime().admitPrograms(packet)) as { op: "callUser"; key: "open"; args: [Admission] } | Admission
  return toolFlow<{ value: typeof value; plan: Admission; action: typeof action }>("programAdmission", value, action)
}

export function captureGrantList(experimentalPrograms: unknown): readonly ExperimentalProgramGrant[] {
  return admitEntry({ experimentalPrograms }, "Grants").value.experimentalPrograms as readonly ExperimentalProgramGrant[]
}
export function captureProgramGrants(input: unknown): ReadonlyMap<string, ProgramGrant> {
  return new Map(captureGrantList(input).map(({ tool, ...grant }) => [tool, Object.freeze(grant)]))
}
export { programConfig } from "./program-config.ts"

export type ProgramFacts = Pick<ToolDefinition, "name" | "description" | "parameters"> & {
  source: string | undefined; generated: boolean; generation: number; context: boolean; outputSchema: ToolDefinition["experimentalOutputSchema"]
}
export function programToolFacts(tools: readonly ToolDefinition[], generation: (tool: ToolDefinition) => number,
  rows: WeakMap<ToolDefinition, ProgramFacts>) {
  const state = { rows, generation, sourceOfTool, isGeneratedControl }
  return tools.map(tool => toolFlow<ProgramFacts>("programFacts", state, tool))
}
