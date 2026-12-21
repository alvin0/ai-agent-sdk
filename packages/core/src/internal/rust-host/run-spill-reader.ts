import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { readSpillTool, SPILL_TOOL_NAME } from "../../agent/tool/output-budget.ts"
import type { SpillStore } from "../../agent/tool/output-budget/types.ts"
import { markControl } from "../../agent/tool/generated-control.ts"

export function runSpillReader(tools: readonly ToolDefinition[], store?: SpillStore): readonly ToolDefinition[] {
  if (store === undefined) return tools
  if (tools.some(tool => tool.name === SPILL_TOOL_NAME)) {
    throw new Error(`tool name "${SPILL_TOOL_NAME}" is reserved by the selected agent mode`)
  }
  return [...tools, markControl(readSpillTool(store))]
}
