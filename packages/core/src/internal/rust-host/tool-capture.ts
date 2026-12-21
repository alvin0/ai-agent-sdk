import type { DispatchToolCallOptions, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"

// Include prototype methods without walking private state. Invocations use
// the original receiver, even when this snapshot passes through another API.
const methods = ["rewritesArguments", "before", "permission", "denied", "around", "after"] as const
export function captureInterceptor(source: ToolInterceptor): ToolInterceptor {
  const row: Record<string, unknown> = { name: source.name }
  for (const key of methods) {
    const method = source[key]
    if (method !== undefined) row[key] = typeof method === "function" ? method.bind(source) : method
  }
  return Object.freeze(row) as unknown as ToolInterceptor
}

export function captureDispatch(input: DispatchToolCallOptions) {
  const options = { ...input }
  // Staged preparation reads the fields once and retains the request as
  // the program child wait registry key.
  options.position = { ...options.position }
  if (options.interceptors !== undefined) options.interceptors = options.interceptors.map(captureInterceptor)
  return options
}

import { toolPipelineBridge } from "../../agent/tool/pipeline-bindings.ts"
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"
export function dispatchCaptured(operation: string, input: DispatchToolCallOptions): Promise<ToolExecutionResult> {
  try {
    const options = captureDispatch(input)
    const { callId, toolName, rawArguments } = options.call
    options.call = { callId, toolName, rawArguments }
    return toolPipelineBridge(operation, options)
  }
  catch (error) { return Promise.reject(error) }
}
