import { installCompanionBridge } from '../../internal/rust-host/companion.ts'
import { agentGlue } from '../mode/glue.ts'
import { AgentSdkError } from '../../errors/index.ts'
import type { ToolExecutionResult } from './definition.ts'

export interface ToolErrorModelInput {
  readonly code: string; readonly message: string
}

/** `false` preserves legacy error text; a callback can render a custom neutral message. */
export type ToolErrorRendering = false | ((error: ToolErrorModelInput) => string)

/** What the loop should do with a tool failure. */
export type ToolErrorDisposition =
  /** Feed the message back as the tool's result and let the model try again. */
  | 'respond-to-model'
  /** End the turn. A contract violation the model cannot recover from. */
  | 'fatal'

/** Codes the tool layer itself produces. */
export const TOOL_ERROR_CODES = Object.freeze({
  /** The model named a tool that is not registered or not visible to it. */
  UNKNOWN_TOOL: 'UNKNOWN_TOOL', INVALID_ARGUMENTS: 'INVALID_ARGUMENTS', MALFORMED_ARGUMENTS: 'MALFORMED_ARGUMENTS',
  /** The tool exceeded its declared `timeoutMs`. */
  TIMEOUT: 'TOOL_TIMEOUT', ABORTED: 'TOOL_ABORTED', ABORTED_BEFORE_DISPATCH: 'TOOL_ABORTED_BEFORE_DISPATCH',
  /** An interceptor refused the call. */
  DENIED: 'TOOL_DENIED', INVALID_RESULT: 'INVALID_TOOL_RESULT', FAILED: 'TOOL_FAILED',
  BUDGET_EXHAUSTED: 'TOOL_BUDGET_EXHAUSTED',
  /** Caller-owned durability failed before the tool side effect. */
  CHECKPOINT_FAILED: 'CHECKPOINT_FAILED', TEARDOWN_TIMEOUT: 'TOOL_TEARDOWN_TIMEOUT',
} as const)

/**
 * A tool failure, carrying its disposition.
 *
 * Construct through {@link ToolError.respondToModel} or {@link ToolError.fatal}
 * rather than the constructor, so the disposition is always a deliberate choice
 * at the throw site instead of a default nobody looked at.
 */
export class ToolError extends AgentSdkError {
  /** Whether this ends the turn or becomes the tool's result. */
  readonly disposition: ToolErrorDisposition

  constructor(message: string, disposition: ToolErrorDisposition, code?: string, options?: ErrorOptions)
  constructor(message: string, disposition: ToolErrorDisposition, code: string | undefined = undefined,
    options?: ErrorOptions) {
    super(message, agentGlue<string>('toolErrorCode', [code], hooks), options)
    this.name = 'ToolError'
    this.disposition = disposition
  }

  /**
   * The normal case: report the failure to the model and continue the turn.
   *
   * Write the message FOR THE MODEL. It is the only thing the model will see, so
   * "file not found: /tmp/x.txt" is useful and "ENOENT" is not.
   * @param message - model-facing explanation of what went wrong.
   * @param code - stable code for routing and metrics.
   * @param options - optional cause.
   */
  static respondToModel(message: string, code?: string, options?: ErrorOptions): ToolError
  static respondToModel(message: string, code: string | undefined = undefined, options?: ErrorOptions): ToolError {
    return new ToolError(message, 'respond-to-model', code, options)
  }

  /**
   * The rare case: end the turn.
   *
   * Reserve this for a broken contract — a tool registered with the wrong shape,
   * a host invariant violated — where letting the model retry would just produce
   * the same failure with more tokens spent.
   * @param message - operator-facing explanation.
   * @param code - stable code for routing.
   * @param options - optional cause.
   */
  static fatal(message: string, code?: string, options?: ErrorOptions): ToolError
  static fatal(message: string, code: string | undefined = undefined, options?: ErrorOptions): ToolError {
    return new ToolError(message, 'fatal', code, options)
  }
}

const hooks = { ToolError }
export function publicToolException(error: unknown, publicOnly?: boolean): unknown {
  return agentGlue('publicToolException', [error, publicOnly], hooks)
}
/**
 * Read the disposition of an arbitrary thrown value.
 *
 * Anything that is not an explicitly fatal {@link ToolError} is treated as
 * `respond-to-model`. That default is the point: an ordinary `TypeError` from
 * inside a tool body should reach the model as a failed tool result, not kill the
 * user's turn.
 * @param value - the caught value.
 * @returns the disposition to apply.
 */
export function toolErrorDisposition(value: unknown): ToolErrorDisposition {
  return agentGlue('toolErrorDisposition', [value], hooks)
}
/**
 * Render only the stable code and safe message into model-visible tool content.
 *
 * Only the default `Error: <message>` content is rewritten. Content a tool or
 * interceptor wrote for the model (block feedback, replacements, images) is
 * passed through as written.
 */
export function renderToolError(result: ToolExecutionResult,
  rendering: ToolErrorRendering | undefined): ToolExecutionResult {
  return agentGlue('renderToolError', [result, rendering], hooks)
}
export function resolveToolErrorRendering(value: unknown): ToolErrorRendering | undefined {
  return agentGlue('toolErrorRendering', [value], hooks)
}

installCompanionBridge(ToolError)
