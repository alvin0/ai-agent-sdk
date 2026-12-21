import type { ToolReply, PreparedTool } from "./run-engine-tools.ts"
import type { ToolCallRequest } from "../../agent/tool/pipeline-contract.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { toolContract } from "./tool-host-contract.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import type { ContentBlock } from "../../message/index.ts"

export function hostMessage(error: unknown): string {
  const contract = toolContract()
  if (error instanceof Error && error.message.length > 0) return error.message
  const text = String(error)
  return text.length !== 0 ? text : contract.emptyMessage
}

function toolFailure(code: string, message: string, additionalContext?: ContentBlock[]): ToolReply {
  return { error: { code, message }, additionalContext }
}

export function prepare(call: ToolCallRequest, tool?: ToolDefinition): PreparedTool {
  if (tool === undefined) return { error: { missing: call.toolName } }
  let decoded: unknown
  try {
    const input = call.rawArguments.trim()
    decoded = JSON.parse(input || toolContract().emptyArguments)
  } catch (error) {
    return { error: { decode: hostMessage(error) } }
  }
  try {
    return { call, tool, args: tool.parse ? tool.parse(decoded) : decoded }
  } catch (error) {
    return { error: { parse: hostMessage(error) } }
  }
}

export function failedExecution(
  tool: ToolDefinition, args: unknown, error: unknown, additionalContext: ContentBlock[], signal: AbortSignal,
): ToolReply {
  const isTool = error instanceof ToolError
  const fatal = isTool && error.disposition === "fatal"
  const verdict = toolPolicy<{ kind: "throw" | "cancel" | "meta"; code: string; message: string }>("executionFailure", {
    tool: isTool, fatal,
    cancelled: signal.aborted, code: isTool && !fatal ? error.code : undefined,
  })
  if (verdict.kind === "throw") throw error
  if (verdict.kind === "cancel") return toolFailure(verdict.code, verdict.message)
  const failure = toolFailure(verdict.code, hostMessage(error), additionalContext)
  try { failure.meta = tool.meta?.(undefined, args) }
  catch { /* Do not replace the primary failure with a metadata error. */ }
  return failure
}
