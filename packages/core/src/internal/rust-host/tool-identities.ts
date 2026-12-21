import type { ToolDefinition } from "../../agent/tool/definition.ts"

// The JS closure table and its filtered views share one identity namespace.
// Registration and filtering remain with the existing admission operations.
export const catalogIdentities = new WeakMap<object, object>()

export function openToolTable(receiver: object): Map<string, ToolDefinition> {
  const tools = new Map<string, ToolDefinition>()
  catalogIdentities.set(receiver, tools)
  return tools
}
