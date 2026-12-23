import type { DispatchToolCallOptions, PreparedToolCall } from './pipeline-contract.ts'
import { materializeToolArgument } from './argument-input.ts'
import { parseRawArguments } from './pipeline-support.ts'
import { publicToolException } from './errors.ts'
import { toolEntries } from '../../internal/rust-host/tool-host-contract.ts'

type Failure = { isError: boolean } & Record<'code' | 'type' | 'display' | 'prefix' | 'detail' | 'suffix', string>
const hooks = {
  materializeToolArgument, parseRawArguments, publicToolException,
  failure({ isError, code, type, display, prefix, detail, suffix }: Failure) {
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
  return toolEntries().prepareEffects(options, [catalog, toolName], rawArguments, context, hooks) as PreparedToolCall
}
