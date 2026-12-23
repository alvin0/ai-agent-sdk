import { readSpillTool } from "../../agent/tool/output-budget.ts"
import type { SpillStore } from "../../agent/tool/output-budget/types.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { markControl } from "../../agent/tool/generated-control.ts"

export const spillReader = (store: SpillStore): ToolDefinition => markControl(readSpillTool(store))
