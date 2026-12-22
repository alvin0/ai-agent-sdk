import { toolContract, toolFlow } from "./tool-host-contract.ts"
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

import { ToolError } from "../../agent/tool/errors.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { reflection } from "../../primitives/json-check.ts"

function parseJson(text: string): unknown { return JSON.parse(text) }

export function prepare(call: ToolCallRequest, tool?: ToolDefinition): PreparedTool {
  return toolFlow("prepareCall", call, tool, parseJson)
}

export function concurrency(tool: ToolDefinition, args: unknown): boolean {
  return toolFlow("classify", tool, args)
}

export function execute(
  prepared: PreparedTool<Omit<ToolCallRequest, "rawArguments">>, turn: number, step: number, signal: AbortSignal, expired?: () => boolean,
  run?: Pick<ToolRunContext, "runId" | "conversationId" | "logger">,
  lifetime?: "caller",
): ToolReply | Promise<ToolReply> {
  const contract = toolContract()
  let call: Omit<ToolCallRequest, "rawArguments">, tool: ToolDefinition, args: unknown
  let body = signal
  let concludesTurn = false
  const additionalContext: ContentBlock[] = []
  const failed = (error: unknown) => toolFlow<ToolReply>("failure", error, {
    tool, args, additionalContext, signal, ToolError, toolPolicy,
  })
  const port = {
    open(input: Extract<typeof prepared, { tool: ToolDefinition }>) {
      ({ call, tool, args } = input)
      return AbortSignal.any
    },
    isolate() { body = AbortSignal.any([signal]) },
    execute() {
      const context: ToolRunContext = {
        ...run, turn, step, callId: call.callId, toolName: call.toolName, signal: body,
        concludeTurn() { concludesTurn = true },
        addContext(input) { additionalContext.push(...toolFlow<ContentBlock[]>("add", input)) },
      }
      bindNestedToolPort(call, context)
      return tool.execute(args, context)
    },
    adopt(value: Promise<JsonValue | void>): Promise<ToolReply> {
      return Promise.resolve(value).then(output => toolFlow<ToolReply>("render", port, output), failed)
    },
    failed, expired, reflection,
    cancelled: () => ({ error: { ...contract.cancelled } }),
    invalid: (facts: number) => ({ facts, uncapturedTool: `${tool.name}` }),
    omit: () => tool.omitResultValue,
    render: (value: JsonValue | undefined, renderedValue: boolean | undefined) => ({
      facts: 0, value, renderedValue, additionalContext, concludesTurn,
      content: tool.render?.(value, args), meta: tool.meta?.(value, args),
    }),
    renderFailure: (value: JsonValue | undefined, renderedValue: boolean | undefined, error: unknown) => ({
      facts: 0, value, renderedValue, additionalContext, concludesTurn, renderError: toolFlow<string>("hostMessage", error),
    }),
  }
  return toolFlow("execute", prepared, port, lifetime)
}

/** Both the parent and nested host retain thrown values by identity. */
export function toolFaultSink(errors: unknown[]) {
  return (cause: unknown): ToolFault => {
    const { type, message, code } = safeErrorRecord(cause)
    return { kind: toolContract().callbacks.fault, error: errors.push(cause) - 1, diagnostic: { type, message, ...(code === undefined ? {} : { code }) } }
  }
}

export function aroundOutcome(receipt: BodyReceipt): BodyValue {
  return toolFlow("outcome", receipt)
}
