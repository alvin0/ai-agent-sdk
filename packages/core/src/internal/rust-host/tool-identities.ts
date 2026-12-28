import type { ToolDefinition } from "../../agent/tool/definition.ts"

// The JS closure table and its filtered views share one identity namespace.
// Registration and filtering remain with the existing admission operations.
export const catalogIdentities = new WeakMap<object, object>()

class ToolTable extends Map<string, ToolDefinition> {
  revision = 0
  override set(name: string, tool: ToolDefinition) {
    this.revision++
    return super.set(name, tool)
  }
  override delete(name: string) {
    this.revision++
    return super.delete(name)
  }
}

export function toolRevision(receiver: object): number | undefined {
  const tools = catalogIdentities.get(receiver)
  return tools instanceof ToolTable ? tools.revision : undefined
}

export function openToolTable(receiver: object): Map<string, ToolDefinition> {
  const tools = new ToolTable()
  catalogIdentities.set(receiver, tools)
  return tools
}
