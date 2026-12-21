import type { DispatchToolCallOptions, ToolCallRequest } from './pipeline-contract.ts'
import type { ToolDefinition } from './definition.ts'
import { ToolRegistry } from './registry.ts'
import { materializeToolArgument } from './argument-input.ts'
import { captured } from './callback-binding.ts'
import type { ToolReply } from '../../internal/rust-host/run-engine-tools.ts'
import { toolFlow } from '../../internal/rust-host/tool-host-contract.ts'

const { stringify } = JSON
export function serverFacts(config: object): object {
  return toolFlow('serverFacts', config, ToolRegistry)
}

export function serverTool(catalog: DispatchToolCallOptions['catalog'], call: ToolCallRequest,
  signal: AbortSignal, pipelineFields: readonly (keyof ToolDefinition)[]) {
  return toolFlow<{ kind: 'pipeline' } | { kind: 'invoke'; tool: ToolDefinition; args: unknown }>(
    'serverTool', catalog, call, { signal, pipelineFields, ToolRegistry, captured, materializeToolArgument })
}

export function describe(reply: ToolReply | undefined, indent: number) {
  return toolFlow('describe', reply, indent, stringify)
}

export function serverException(completion: { thrown: unknown } | { reply: ToolReply } | undefined) {
  return toolFlow('exception', completion)
}
