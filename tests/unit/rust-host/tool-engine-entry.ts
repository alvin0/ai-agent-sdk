import { toolFlow } from "../../../packages/core/src/internal/rust-host/tool-host-contract.ts"
import { prepareCall } from "../../../packages/core/src/internal/rust-host/run-tool-handles.ts"
import { executionHost, type ToolReply } from "../../../packages/core/src/internal/rust-host/run-engine-tools.ts"
import type { ToolCallRequest } from "../../../packages/core/src/agent/tool/pipeline-contract.ts"
import type { ToolDefinition, ToolRunContext } from "../../../packages/core/src/agent/tool/definition.ts"

type PreparedTool<C = ToolCallRequest> =
  | { call: C; tool: ToolDefinition; args: unknown }
  | { error: NonNullable<ToolReply["error"]> }

export function prepare(call: ToolCallRequest, tool?: ToolDefinition): PreparedTool {
  return prepareCall(call, tool)
}

export function execute(
  prepared: PreparedTool<Omit<ToolCallRequest, "rawArguments">>, turn: number, step: number, signal: AbortSignal, expired?: () => boolean,
  run?: Pick<ToolRunContext, "runId" | "conversationId" | "logger">,
  lifetime?: "caller",
): ToolReply | Promise<ToolReply> {
  return toolFlow("execute", prepared, [turn, step, signal, expired, run, lifetime], executionHost)
}

import { beforeState } from "../../../packages/core/src/internal/rust-host/run-tool-policy.ts"
export const beforeInvocation = beforeState
