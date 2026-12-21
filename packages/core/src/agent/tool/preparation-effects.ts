import type { ToolDefinition, ToolExecutionMode, ToolFailure } from './definition.ts'
import type { DispatchToolCallOptions, PreparedToolCall, ToolCallContext } from './pipeline-contract.ts'
import { materializeToolArgument } from './argument-input.ts'
import { parseRawArguments } from './pipeline-support.ts'
import { publicToolException } from './errors.ts'
import { hostMessage } from '../../internal/rust-host/tool-arguments.ts'
import { toolContract } from '../../internal/rust-host/tool-host-contract.ts'

type Template = { prefix: string, suffix: string, code: string }
export interface PreparationPlan {
  missing: Template
  malformed: Template
  invalid: Template
  display: string
  blocked: ToolExecutionMode
  isError: true
  contentType: 'text'
  unclassified: ToolExecutionMode
  classifierFailed: ToolExecutionMode
}

function failure(plan: PreparationPlan, template: Template, detail: string): ToolFailure {
  const message = template.prefix + detail + template.suffix
  return { isError: plan.isError, error: { message, code: template.code }, content: [{ type: plan.contentType, text: plan.display + message }] }
}

function classify(plan: PreparationPlan, tool: ToolDefinition, options: DispatchToolCallOptions, context: ToolCallContext): ToolExecutionMode {
  const args = context.args
  if (options.interceptors?.some(policy => {
    const reply = policy.rewritesArguments?.(context)
    const permission = policy.permission
    return reply ?? permission !== undefined
  })) return plan.blocked
  if (tool.isConcurrencySafe === undefined) return plan.unclassified
  try { return tool.isConcurrencySafe(args) === true ? 'parallel' : 'exclusive' }
  catch { return plan.classifierFailed }
}

/** Execute host-only reads, parser and classifier callbacks against the compiled Rust plan. */
export function prepareToolEffects(options: DispatchToolCallOptions): PreparedToolCall {
  const plan = toolContract().preparation
  const { catalog, call, position, signal, parentCallId, logger } = options
  const { toolName, callId, rawArguments } = call
  const tool = catalog.get(toolName)
  let args: unknown
  let rejected: ToolFailure | undefined
  if (tool === undefined) {
    rejected = failure(plan, plan.missing, toolName)
  } else {
    const raw = rawArguments
    let value = materializeToolArgument(raw)
    if (value === undefined) {
      const decoded = parseRawArguments(raw)
      if (decoded.ok) value = decoded.value
      else rejected = failure(plan, plan.malformed, decoded.message)
    }
    if (rejected === undefined) {
      if (tool.parse === undefined) args = value
      else {
        try { args = tool.parse(value) }
        catch (error) {
          const { publicErrorsOnly } = options
          const cause = publicErrorsOnly
            ? publicToolException(error, publicErrorsOnly) : error
          rejected = failure(plan, plan.invalid, hostMessage(cause))
        }
      }
    }
  }
  const context: ToolCallContext = {
    ...position, callId, toolName, tool, rawArguments, args, signal,
    ...(parentCallId === undefined ? undefined : { parentCallId }),
    ...(logger === undefined ? undefined : { logger }),
  }
  if (rejected !== undefined) return { options, context, argumentFailure: rejected, mode: plan.blocked }
  return { options, context, mode: classify(plan, tool!, options, context) }
}
