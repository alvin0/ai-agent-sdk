import { toolFlow } from "./tool-host-contract.ts"
import type { BodyReceipt, ToolFault } from "./run-protocol.ts"
import type { BodyValue } from "./run-tool-around.ts"
import { safeErrorRecord } from "../../observation/index.ts"
import { bindNestedToolPort } from "../../agent/tool/nested.ts"
import type { ToolCallRequest } from "../../agent/tool/pipeline-contract.ts"
import type { ToolDefinition, ToolRunContext } from "../../agent/tool/definition.ts"
import type { ContentBlock } from "../../message/index.ts"
import type { JsonObject, JsonValue } from "../../primitives/index.ts"

export type ToolPreparation =
  | { kind: "ready"; args: number; mode: "parallel" | "exclusive" | boolean }
  | { kind: "failed"; error: ToolFailure }

type ToolFailure = { code: string; message: string } | { missing: string } | { decode: string } | { parse: string }

export type ToolReply = {
  admitted?: false
  value?: JsonValue | undefined
  content?: readonly ContentBlock[] | undefined
  meta?: JsonObject | undefined
  renderError?: string
  renderedValue?: boolean | undefined
  additionalContext?: ContentBlock[] | undefined
  concludesTurn?: boolean
  error?: ToolFailure
  facts?: number
  uncapturedTool?: string
}

import { ToolError } from "../../agent/tool/errors.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { reflection } from "../../primitives/json-check.ts"

export function parseJson(text: string): unknown { return JSON.parse(text) }

export function concurrency(tool: ToolDefinition, args: unknown): boolean {
  return toolFlow("classify", tool, args)
}

type BodyState = { additionalContext: ContentBlock[]; concludesTurn: boolean }
export const executionHost = {
  reflection, ToolError, toolPolicy,
  isolate: (signal: AbortSignal) => AbortSignal.any([signal]),
  state(concludesTurn: boolean): BodyState { return { additionalContext: [], concludesTurn } },
  result({ additionalContext, concludesTurn }: BodyState, facts: number, value: unknown, renderedValue: boolean) {
    return { facts, value, renderedValue, additionalContext, concludesTurn }
  },
  name(tool: ToolDefinition) { return `${tool.name}` },
  invoke(
    state: BodyState, call: ToolCallRequest,
    tool: ToolDefinition, args: unknown, signal: AbortSignal, run: Pick<ToolRunContext, "runId" | "conversationId" | "logger"> | undefined, turn: number, step: number,
  ) {
    const context: ToolRunContext = {
      ...run, turn, step, callId: call.callId, toolName: call.toolName, signal,
      concludeTurn() { state.concludesTurn = true },
      addContext(input) { state.additionalContext.push(...toolFlow<ContentBlock[]>("add", input)) },
    }
    bindNestedToolPort(call, context)
    return tool.execute(args, context)
  },
}

/** Both the parent and nested host retain thrown values by identity. */
export function toolFaultSink(errors: unknown[]) {
  return (cause: unknown): ToolFault => toolFlow("fault", errors, cause, safeErrorRecord(cause))
}

export function aroundOutcome(receipt: BodyReceipt): BodyValue {
  return toolFlow("outcome", receipt)
}
