import { settleSingleTool } from '../../internal/rust-host/single-tool-settlement.ts'
import type { ToolExecutionResult } from './definition.ts'
import type { DispatchToolCallOptions } from './pipeline-contract.ts'
import { ToolRegistry } from './registry.ts'
import { materializeToolArgument } from './argument-input.ts'
import { captured } from './callback-binding.ts'
import { toolFlow } from '../../internal/rust-host/tool-host-contract.ts'
import { captureInterceptor } from '../../internal/rust-host/tool-capture.ts'
import { ToolError } from './errors.ts'
import { executionHost } from '../../internal/rust-host/run-engine-tools.ts'
import { runAbortScope } from '../../internal/rust-host/run-abort-scope.ts'

type Dispatch = (options: DispatchToolCallOptions) => Promise<ToolExecutionResult>
const { stringify } = JSON
const host = {
  ToolRegistry, materializeToolArgument, captured, captureInterceptor, stringify, ToolError, executionHost,
  runAbortScope, settleSingleTool,
}

// Rust captures a configuration once and chooses between a direct call and the
// complete pipeline. A server gets a fixed position from the Rust plan.
export function installSingleDispatch(dispatch: Dispatch): void {
  for (const server of [false, true]) {
    Object.defineProperty(dispatch, Symbol.for(`@alvin0/ai-agent-sdk/prepare-${server ? 'server' : 'single'}-tool`), {
      value: (config: object) => toolFlow('singlePrepare', host, dispatch, [config, server]),
    })
  }
}
