import { invokeSingleTool } from '../../internal/rust-host/single-tool-settlement.ts'
import type { ToolCallPosition, ToolExecutionResult } from './definition.ts'
import type { DispatchToolCallOptions, ToolCallRequest } from './pipeline-contract.ts'
import { ToolRegistry } from './registry.ts'
import { materializeToolArgument } from './argument-input.ts'
import { captured } from './callback-binding.ts'
import { toolFlow } from '../../internal/rust-host/tool-host-contract.ts'
import { captureInterceptor } from '../../internal/rust-host/tool-capture.ts'
import { ToolError } from './errors.ts'
import { requireToolRuntime } from './rust-tool.ts'
import { executionHost } from '../../internal/rust-host/run-engine-tools.ts'
import { runAbortScope } from '../../internal/rust-host/run-abort-scope.ts'

type Configuration = Pick<DispatchToolCallOptions, 'catalog' | 'defaultTimeoutMs' | 'teardownTimeoutMs' | 'approvals' | 'interceptors'>
type Dispatch = (options: DispatchToolCallOptions) => Promise<ToolExecutionResult>
const { stringify, parse } = JSON

// This capability accepts SDK-owned requests. Capture server configuration once.
// Dynamic policies always enter the complete pipeline before any callback runs.
export function installSingleDispatch(dispatch: Dispatch): void {
  Object.defineProperty(dispatch, Symbol.for('@alvin0/ai-agent-sdk/prepare-single-tool'), {
    value: (config: Configuration) => prepare(dispatch, config).invoke,
  })
  // The server supplies raw arguments and a parent signal. Rust chooses
  // the execution position and whether authorization requires the full pipeline.
  Object.defineProperty(dispatch, Symbol.for('@alvin0/ai-agent-sdk/prepare-server-tool'), {
    value(input: Configuration) {
      const { invoke, position } = prepare(dispatch, input)
      return (call: ToolCallRequest, signal: AbortSignal) => invoke(call, signal, position)
    },
  })
}

function prepare(dispatch: Dispatch, input: Configuration) {
  const config = { ...input }
  if (config.interceptors) config.interceptors = config.interceptors.map(captureInterceptor)
  const runtime = requireToolRuntime() as unknown as { preparedToolDispatch(input: string): string }
  const host = {
    config, ToolRegistry, materializeToolArgument, captured, stringify, ToolError, executionHost, runAbortScope,
    send: (packet: object) => parse(runtime.preparedToolDispatch(stringify(packet))),
  }
  const position = toolFlow<ToolCallPosition>('singleSetup', host)
  async function invokeCall(request: ToolCallRequest, signal: AbortSignal, position: ToolCallPosition): Promise<ToolExecutionResult> {
    const { callId, toolName, rawArguments } = request
    const call = { callId, toolName, rawArguments }
    const fallback = () => dispatch({ ...config, call, signal, position })
    const state = { host, call, signal, position }
    const reader = toolFlow<{ scope: ReturnType<typeof runAbortScope>; deadline: ReturnType<typeof setTimeout> | undefined; teardown: number } | undefined>('singleOpen', state)
    if (!reader) return fallback()
    const { scope, deadline, teardown } = reader
    try {
      await Promise.resolve()
      if (scope.signal.aborted) return fallback()
      const completion = await invokeSingleTool(() => toolFlow('singleBody', state), scope.signal, teardown)
      return toolFlow('singleFinish', state, completion)
    } finally {
      clearTimeout(deadline)
      scope.dispose()
    }
  }
  return { invoke: invokeCall, position }
}
