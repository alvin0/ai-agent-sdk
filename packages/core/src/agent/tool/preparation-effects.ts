import type { DispatchToolCallOptions, PreparedToolCall } from './pipeline-contract.ts'
import { materializeToolArgument } from './argument-input.ts'
import { parseRawArguments } from './pipeline-support.ts'
import { publicToolException } from './errors.ts'
import { toolFlow } from '../../internal/rust-host/tool-host-contract.ts'

const hooks = {
  materializeToolArgument, parseRawArguments, publicToolException,
  position: (value: object) => ({ ...value }),
  concat: (prefix: string, detail: string, suffix: string) => prefix + detail + suffix,
}

export function prepareToolEffects(options: DispatchToolCallOptions): PreparedToolCall {
  return toolFlow('prepareEffects', options, hooks)
}
