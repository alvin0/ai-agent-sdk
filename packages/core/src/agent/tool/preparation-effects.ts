import type { DispatchToolCallOptions, PreparedToolCall } from './pipeline-contract.ts'
import type { ToolDefinition } from './definition.ts'
import { materializeToolArgument } from './argument-input.ts'
import { parseRawArguments } from './pipeline-support.ts'
import { publicToolException } from './errors.ts'
import { toolEntries } from '../../internal/rust-host/tool-host-contract.ts'

type Failure = { isError: boolean } & Record<'code' | 'type' | 'display' | 'prefix' | 'suffix', string>
const hooks = {
  parseRawArguments, publicToolException,
  /** Run the parser of the tool, if it has one. Rust reads the outcome. */
  parse(tool: ToolDefinition, value: unknown): [boolean, unknown] {
    if (tool.parse === undefined) return [true, value]
    try { return [true, tool.parse(value)] } catch (error) { return [false, error] }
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
  const value = materializeToolArgument(rawArguments)
  const entries = toolEntries()
  // A parser that throws below a Rust frame needs more time to record its
  // stack. Without an outcome, Rust decodes the text and starts the parser.
  const outcome = tool === undefined || value === undefined ? undefined : hooks.parse(tool, value)
  const request = [toolName, rawArguments, outcome]
  return entries.prepareEffects(options, tool, request, context, hooks) as PreparedToolCall
}
