import type { DispatchToolCallOptions, PreparedToolCall } from './pipeline-contract.ts'
import type { ToolDefinition } from './definition.ts'
import { materializeToolArgument } from './argument-input.ts'
import { parseRawArguments } from './pipeline-support.ts'
import { publicToolException } from './errors.ts'
import { toolEntries } from '../../internal/rust-host/tool-host-contract.ts'

type Failure = { isError: boolean } & Record<'code' | 'type' | 'display' | 'prefix' | 'suffix', string>
const hooks = {
  parseRawArguments, publicToolException,
  // Catching a throw here costs less than letting it cross into the engine.
  parse(tool: ToolDefinition, value: unknown): [boolean, unknown] {
    try { return [true, tool.parse!(value)] } catch (error) { return [false, error] }
  },
  failure({ isError, code, type, display, prefix, suffix }: Failure, detail: string) {
    const message = prefix + detail + suffix
    return { isError, error: { message, code }, content: [{ type, text: display + message }] }
  },
}

export function prepareToolEffects(options: DispatchToolCallOptions): PreparedToolCall {
  const { catalog, call, position, signal, parentCallId, logger } = options
  const { toolName, callId, rawArguments } = call
  const context = (tool: unknown, args: unknown) => ({
    ...position, callId, toolName, tool, rawArguments, args, signal,
    ...(parentCallId === undefined ? undefined : { parentCallId }),
    ...(logger === undefined ? undefined : { logger }),
  })
  const tool = catalog.get(toolName)
  const request = [toolName, rawArguments, materializeToolArgument(rawArguments)]
  return toolEntries().prepareEffects(options, tool, request, context, hooks) as PreparedToolCall
}
