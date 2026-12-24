import type { DispatchToolCallOptions, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"

import { toolFlow } from "./tool-host-contract.ts"

export function captureInterceptor(source: ToolInterceptor): ToolInterceptor {
  return toolFlow("capture", source)
}

function snapshot(input: DispatchToolCallOptions) {
  const options = { ...input }
  return { ...options, position: { ...options.position } }
}
const capture = {
  captureInterceptor,
  call(options: DispatchToolCallOptions, { callId, toolName, rawArguments }: DispatchToolCallOptions["call"]) {
    return { ...options, call: { callId, toolName, rawArguments } }
  },
}

export function captureDispatch(input: DispatchToolCallOptions) {
  return toolFlow<DispatchToolCallOptions>("dispatchCapture", snapshot(input), capture, false)
}

import { toolPipelineBridge } from "../../agent/tool/pipeline-bindings.ts"
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"
export function dispatchCaptured(operation: string, input: DispatchToolCallOptions): Promise<ToolExecutionResult> {
  try {
    return toolPipelineBridge(operation, toolFlow("dispatchCapture", snapshot(input), capture, true))
  } catch (error) { return Promise.reject(error) }
}
