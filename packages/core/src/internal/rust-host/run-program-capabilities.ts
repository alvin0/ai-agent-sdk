import { toolFlow } from "./tool-host-contract.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { isGeneratedControl } from "../../agent/tool/generated-control.ts"
import type { ProgramGrant, ExperimentalProgramGrant } from "../../agent/tool/nested.ts"
import { grantConstraints, inheritedHidden, inheritedScope, sourceOfTool,
  usesDefaultProgramSource } from "../../agent/tool/program-grant.ts"
import { methodView, entrySnapshot } from "./entry-snapshot.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"


import { lifecycleFields } from "./run-engine.ts"

const sections = ["id", "resolve", "retractionText"]
const turn = new Map([["contextSections", sections]])
const agent = new Map([...turn, ["lifecycleHooks", lifecycleFields]])
// Only the hooks read directly by a wrapper survive its object spread.
const scoped = new Map([...agent, ["hooks", ["beforeStep", "afterToolBatch", "onTurnEnd", "beforeCompletion"]]])
const deep = new Map([...agent, ["hooks", ["onTurnEnd"]]])
const layout = {
  live: (value: object, names?: readonly string[]) => names === lifecycleFields && "handler" in value,
  tagFunctions: true,
  elementCapture: new Map([["interceptors", methodView]]),
  opaque: new Set(["registry", "tools", "history", "approvals", "logger", "accounting", "spillStore", "signal",
    "userInput", "lifecycleScope"]),
  shallow: new Set(["interceptors"]),
  receivers: new Set(["hooks", "contextSections"]),
  descriptors: new Set<PropertyKey>(["allow", grantConstraints, inheritedHidden]),
  symbols: [inheritedHidden, grantConstraints],
  brands: [inheritedScope, usesDefaultProgramSource],
}
interface Admission {
  programs?: import("../../primitives/index.ts").JsonObject
  execution: { config: object }
  system?: string
  forcedSystem?: string
}
export function captureTurn(input: import("../../agent/loop/turn/types.ts").RunTurnOptions | import(
  "../../agent/mode/run-agent.ts").RunAgentOptions, purpose: "Turn" | "Agent") {
  const scope = ("lifecycleHooks" in input && input.lifecycleHooks !== undefined)
    || ("lifecycleScope" in input && input.lifecycleScope !== undefined)
  const basic = scope ? scoped : agent
  const agentFields = "mode" in input && typeof input.mode === "string" && input.mode.startsWith("deep")
    ? deep : basic
  const inherited = purpose === "Turn" ? turn : agentFields
  return entrySnapshot(input, purpose, { ...layout, inherited })
}
// Preserve the distinction between a provider's tool and caller-supplied grants
// when the same frozen session template is used for several workers.
const providers = new WeakMap<object, string>()

function sessionEntry<T extends object>(input: T) {
  const list = (input as { experimentalPrograms?: object }).experimentalPrograms
  const providerTool = list && providers.get(list)
  return providerTool === undefined ? input : { ...input, providerTool }
}

export function admitEntry<T extends object>(input: T, purpose: "Turn" | "Agent" | "Grants" | "Programs") {
  const facts = purpose === "Programs" ? sessionEntry(input) : input
  const { value, packet } = entrySnapshot(facts, purpose, layout)
  const action = JSON.parse(requireRustRuntime().admitPrograms(packet))
  return toolFlow<{ value: typeof value; plan: Admission }>("programAdmission", value, action)
}

export function captureGrantList(experimentalPrograms: unknown, provider?: ExperimentalProgramGrant) {
  const list = admitEntry({ experimentalPrograms }, "Grants").value.experimentalPrograms as
    readonly ExperimentalProgramGrant[]
  if (provider) providers.set(list, provider.tool)
  return list
}
export function captureProgramGrants(input: unknown): ReadonlyMap<string, ProgramGrant> {
  return new Map(captureGrantList(input).map(({ tool, ...grant }) => [tool, Object.freeze(grant)]))
}

export type ProgramFacts = Pick<ToolDefinition, "name" | "description" | "parameters"> & {
  source: string | undefined; generated: boolean; generation: number; context: boolean;
    outputSchema: ToolDefinition["experimentalOutputSchema"]
}
export function programToolFacts(tools: readonly ToolDefinition[], generation: (tool: ToolDefinition) => number,
  rows: WeakMap<ToolDefinition, ProgramFacts>) {
  const state = { rows, generation, sourceOfTool, isGeneratedControl }
  return tools.map(tool => toolFlow<ProgramFacts>("programFacts", state, tool))
}
