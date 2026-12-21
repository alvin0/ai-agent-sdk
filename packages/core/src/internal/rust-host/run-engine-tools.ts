import { toolContract } from "./tool-host-contract.ts"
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

export type PreparedTool<C = ToolCallRequest> =
  | { call: C; tool: ToolDefinition; args: unknown }
  | { error: ToolFailure }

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

import { renderResult } from "./tool-execution-result.ts"
import { failedExecution } from "./tool-arguments.ts"
export { prepare } from "./tool-arguments.ts"
export { concurrency } from "./tool-execution-result.ts"

export function execute(
  prepared: PreparedTool<Omit<ToolCallRequest, "rawArguments">>, turn: number, step: number, signal: AbortSignal, expired?: () => boolean,
  run?: Pick<ToolRunContext, "runId" | "conversationId" | "logger">,
  lifetime?: "caller",
): ToolReply | Promise<ToolReply> {
  const contract = toolContract()
  const { callbacks } = contract
  if ("error" in prepared) {
    return { ...prepared, admitted: callbacks.admittedFailure }
  }
  const { call, tool, args } = prepared
  // A completed body is still part of the turn. A program child or an
  // independent dispatch already has a signal belonging to its caller.
  const body = typeof AbortSignal.any === "function" && lifetime !== "caller"
    ? AbortSignal.any([signal]) : signal
  let concludesTurn = false
  const additionalContext: ContentBlock[] = []
  let value: ReturnType<ToolDefinition["execute"]>
  try {
    const context: ToolRunContext = {
      ...run, turn, step, callId: call.callId, toolName: call.toolName, signal: body,
      concludeTurn() { concludesTurn = true },
      addContext(input) {
        if (typeof input === "string") additionalContext.push({ type: "text", text: input })
        else additionalContext.push(...input)
      },
    }
    bindNestedToolPort(call, context)
    value = tool.execute(args, context)
    if (value !== null && typeof value === "object" && "then" in value) {
      return Promise.resolve(value).then(
        output => renderResult(contract, tool, args, output, additionalContext, concludesTurn, expired),
        error => failedExecution(tool, args, error, additionalContext, signal),
      )
    }
  } catch (error) {
    return failedExecution(tool, args, error, additionalContext, signal)
  }
  return renderResult(contract, tool, args, value, additionalContext, concludesTurn, expired)
}

/** Both the parent and nested host retain thrown values by identity. */
export function toolFaultSink(errors: unknown[]) {
  return (cause: unknown): ToolFault => {
    const { type, message, code } = safeErrorRecord(cause)
    return { kind: toolContract().callbacks.fault, error: errors.push(cause) - 1, diagnostic: { type, message, ...(code === undefined ? {} : { code }) } }
  }
}

export function aroundOutcome(receipt: BodyReceipt): BodyValue {
  const { outcome } = toolContract().callbacks
  switch (receipt.kind) {
    case "result": return { kind: outcome.result, result: receipt.result }
    case "fault": return { kind: outcome.fault, error: receipt.error, diagnostic: receipt.diagnostic }
    case "timedOut": return receipt
  }
}
