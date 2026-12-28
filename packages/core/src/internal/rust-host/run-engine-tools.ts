import { executeBody } from "./run-tool-handles.ts"
import { toolFlow } from "./tool-host-contract.ts"
import type { ToolFault } from "./run-protocol.ts"
import { safeErrorRecord } from "../../observation/index.ts"
import { bindNestedToolPort } from "../../agent/tool/nested.ts"
import type { ToolCallRequest } from "../../agent/tool/pipeline-contract.ts"
import type { ToolDefinition, ToolRunContext } from "../../agent/tool/definition.ts"
import type { ContentBlock } from "../../message/index.ts"
import type { JsonObject, JsonValue } from "../../primitives/index.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { reflection } from "../../primitives/json-check.ts"
import { detachedFrozen } from "../../primitives/snapshot.ts"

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
  unshared?: Omit<ToolFault, "kind">
}


export function parseJson(text: string): unknown { return JSON.parse(text) }

type BodyState = { additionalContext: ContentBlock[]; concludesTurn: boolean }
export const executionHost = {
  execute: executeBody, reflection, ToolError, toolPolicy, detachedFrozen, safeErrorRecord,
  isolate: (signal: AbortSignal) => AbortSignal.any([signal]),
  state(concludesTurn: boolean): BodyState { return { additionalContext: [], concludesTurn } },
  result({ additionalContext, concludesTurn }: BodyState, facts: number, value: unknown, renderedValue: boolean) {
    return { facts, value, renderedValue, additionalContext, concludesTurn }
  },
  name(tool: ToolDefinition) { return `${tool.name}` },
  invoke(
    state: BodyState, call: ToolCallRequest,
    tool: ToolDefinition, args: unknown, signal: AbortSignal, run: Pick<ToolRunContext,
    "runId" | "conversationId" | "logger"> | undefined, turn: number, step: number,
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

/** A program reads a nested result. The history never holds it, so Rust checks less of it. */
export const nestedHost = { ...executionHost, nested: true }

/** Both the parent and nested host retain thrown values by identity. */
export function toolFaultSink(errors: unknown[]) {
  return (cause: unknown): ToolFault => toolFlow("fault", errors, cause, executionHost)
}
