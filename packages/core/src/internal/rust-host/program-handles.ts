import { toolFlow } from "./tool-host-contract.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"

export function programGenerations() {
  const state = { ids: new WeakMap<ToolDefinition, number>(), next: 0 }
  return (tool: ToolDefinition) => toolFlow<number>("authorityGeneration", state, tool)
}
