import { effectReceipt } from "./run-effect-binding.ts"
import type { NestedToolDescriptor } from "../../agent/tool/nested.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { deepFreeze } from "../../primitives/index.ts"
import type { ContextSectionReply } from "./run-context-section.ts"

export type ProgramContextRequest = { name: string } & (
  | { kind: "absent" }
  | { kind: "tooLarge"; size: number }
  | { kind: "render"; tools: NestedToolDescriptor[] }
)

/** Invoke only registered user renderers. Rust retains the sections and applies the replies. */
export function resolveProgramContexts(requests: readonly ProgramContextRequest[],
  tools: readonly ToolDefinition[], reporter?: unknown): ContextSectionReply[] {
  const renderers = tools.map(tool => [tool.name, tool.experimentalProgramContext])
  return effectReceipt("programContexts", requests, renderers, deepFreeze, reporter)
}
