import { toolFlow } from "../../../packages/core/src/internal/rust-host/tool-host-contract.ts"
import { executionHost, parseJson, type ToolReply } from "../../../packages/core/src/internal/rust-host/run-engine-tools.ts"
import type { ToolCallRequest } from "../../../packages/core/src/agent/tool/pipeline-contract.ts"
import type { ToolDefinition, ToolRunContext } from "../../../packages/core/src/agent/tool/definition.ts"

type PreparedTool<C = ToolCallRequest> =
  | { call: C; tool: ToolDefinition; args: unknown }
  | { error: NonNullable<ToolReply["error"]> }

export function prepare(call: ToolCallRequest, tool?: ToolDefinition): PreparedTool {
  return toolFlow("prepareCall", call, tool, parseJson)
}

export function execute(
  prepared: PreparedTool<Omit<ToolCallRequest, "rawArguments">>, turn: number, step: number, signal: AbortSignal, expired?: () => boolean,
  run?: Pick<ToolRunContext, "runId" | "conversationId" | "logger">,
  lifetime?: "caller",
): ToolReply | Promise<ToolReply> {
  return toolFlow("execute", prepared, [turn, step, signal, expired, run, lifetime], executionHost)
}

import { beforeState } from "../../../packages/core/src/internal/rust-host/run-tool-policy.ts"
import type { ToolCallContext } from "../../../packages/core/src/agent/tool/pipeline-contract.ts"
import type { Verdict } from "../../../packages/core/src/internal/rust-host/run-interceptors.ts"

export function beforeInvocation(...args: Parameters<typeof beforeState>) {
  return toolFlow<{ input: ToolCallContext; finish(verdict: Verdict): { verdict: Verdict; updated?: number } }>(
    "before", beforeState(...args),
  )
}
