import type { DispatchToolCallOptions, ToolCallRequest } from './pipeline-contract.ts'
import type { ToolDefinition } from './definition.ts'
import { ToolRegistry } from './registry.ts'
import { materializeToolArgument } from './argument-input.ts'
import { captured } from './callback-binding.ts'
import type { ToolReply } from '../../internal/rust-host/run-engine-tools.ts'

const { stringify } = JSON
export function serverFacts(config: Pick<DispatchToolCallOptions, 'catalog' | 'defaultTimeoutMs' | 'teardownTimeoutMs' | 'approvals' | 'interceptors'>) {
  const { catalog, defaultTimeoutMs: timeout, teardownTimeoutMs: teardown } = config
  const registry = catalog instanceof ToolRegistry
  const standardGet = registry && catalog.get === ToolRegistry.prototype.get
  return {
    kind: 'server', registry, standardGet,
    approvals: config.approvals !== undefined, interceptors: config.interceptors !== undefined,
    timeoutSet: timeout !== undefined, teardownSet: teardown !== undefined,
    timeout: typeof timeout === 'number' ? timeout : undefined,
    teardown: typeof teardown === 'number' ? teardown : undefined,
  }
}

export function serverTool(catalog: DispatchToolCallOptions['catalog'], call: ToolCallRequest,
  signal: AbortSignal, pipelineFields: readonly (keyof ToolDefinition)[]) {
  const pipeline = { kind: 'pipeline' } as const
  if (signal.aborted) return pipeline
  const get = catalog.get
  if (get !== ToolRegistry.prototype.get) return pipeline
  const tool = get.call(catalog, call.toolName)
  if (!captured.has(tool!)) return pipeline
  const guarded = pipelineFields.some(key => tool![key] !== undefined)
  if (guarded) return pipeline
  const args = materializeToolArgument(call.rawArguments)
  if (args === undefined) return pipeline
  return { kind: 'invoke' as const, tool: tool!, args }
}

export function describe(reply: ToolReply | undefined, indent: number) {
  if (!reply) return { kind: 'threw' }
  if (reply.error) return { kind: 'failure', ...reply.error }
  const { value } = reply
  const display = value === undefined ? { kind: 'undefined' } : typeof value === 'string'
    ? { kind: 'string', text: value } : { kind: 'json', text: stringify(value, null, indent) }
  return { kind: 'success', display, concludes: reply.concludesTurn === true }
}

export function serverException(completion: { thrown: unknown } | { reply: ToolReply } | undefined) {
  return completion && 'thrown' in completion ? completion.thrown : new TypeError()
}
