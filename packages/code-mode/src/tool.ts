import { defineTool, experimentalNestedToolPort, ToolError } from '@alvin0/ai-agent-sdk-core/agent'
import type { ToolDefinition } from '@alvin0/ai-agent-sdk-core/agent'
import type { JsonValue } from '@alvin0/ai-agent-sdk-core/tools'
import { renderCodeModeTypes } from './render-types.ts'
import { DEFAULT_CODE_MODE_LIMITS, type CodeModeExecutor, type CodeModeLimits } from './types.ts'

export const DEFAULT_CODE_MODE_TOOL_NAME = 'run_code'

const DEFAULT_DESCRIPTION = [
  'Run a short async JavaScript function body that calls tools and returns JSON.',
  'Use `await tools.<name>(args)` with the declarations in context when available.',
  '`await callTool(name, args)` resolves to the tool\'s value and rejects on failure.',
  'End with `return <json>`; only that result comes back to you.',
  'TOOLS lists the tools it may call with their parameters and output schema.',
  '`await callToolResult(name, args, { retain: true })` also returns a handle;',
  '`await loadResult(handle)` reads it back in a later run this turn.',
  'Use it to page, filter, join or aggregate many tool results before answering.',
].join(' ')

export interface CodeModeToolOptions {
  readonly executor: CodeModeExecutor
  /** Defaults to `run_code`. Grant it in `experimentalPrograms` under the same name. */
  readonly name?: string
  readonly description?: string
  readonly types?: false
  readonly limits?: Partial<CodeModeLimits>
  /** Host-supplied code run before the model's code. */
  readonly prelude?: string
}

const encoder = new TextEncoder()
const byteLength = (text: string): number => encoder.encode(text).byteLength

/**
 * Resolve partial limits against the defaults.
 * @throws RangeError when a limit is not a positive safe integer.
 */
export function resolveCodeModeLimits(limits: Partial<CodeModeLimits> = {}): CodeModeLimits {
  const resolved = { ...DEFAULT_CODE_MODE_LIMITS, ...limits }
  for (const [key, value] of Object.entries(resolved)) {
    if (!Number.isSafeInteger(value) || value <= 0) {
      throw new RangeError(`code mode limit ${key} must be a positive safe integer`)
    }
  }
  return Object.freeze(resolved)
}

/**
 * A tool that runs model-written code through `executor`. The code reaches
 * other tools only through the port the scheduler grants this tool; without a
 * grant in `experimentalPrograms` it refuses to run.
 */
export function createCodeModeTool(options: CodeModeToolOptions): ToolDefinition {
  const { executor, prelude } = options
  if (typeof executor?.execute !== 'function' || typeof executor.id !== 'string') {
    throw new TypeError('createCodeModeTool requires an executor with an id and execute()')
  }
  const limits = resolveCodeModeLimits(options.limits)
  return defineTool({
    name: options.name ?? DEFAULT_CODE_MODE_TOOL_NAME,
    description: options.description ?? DEFAULT_DESCRIPTION,
    ...options.types === false ? {} : {
      experimentalProgramContext: catalog => 'Call these tools inside the program with await tools.name(args).\n'
        + renderCodeModeTypes(catalog),
    },
    parameters: {
      type: 'object',
      properties: {
        code: { type: 'string', description: 'Body of an async JavaScript function; end with return.' },
      },
      required: ['code'],
      additionalProperties: false,
    },
    parse(raw: unknown) {
      const code = typeof raw === 'object' && raw !== null ? Reflect.get(raw, 'code') : undefined
      if (typeof code !== 'string' || byteLength(code) > limits.maxSourceBytes) {
        throw new Error(`code must be a string of at most ${String(limits.maxSourceBytes)} bytes`)
      }
      return { code }
    },
    async execute(args: { code: string }, context) {
      const port = experimentalNestedToolPort(context)
      if (port === undefined) {
        throw ToolError.respondToModel('code execution is not enabled for this session', 'PROGRAM_NOT_GRANTED')
      }
      const bridge = { call: port.call.bind(port), load: port.load.bind(port) }
      let run
      try {
        run = await executor.execute({
          code: args.code, catalog: port.catalog(), limits, signal: context.signal,
          ...prelude === undefined ? {} : { prelude },
        }, bridge)
      } catch {
        // An executor bug is not a sandbox escape, but it is not a result either.
        throw ToolError.respondToModel('the code executor failed', 'EXECUTOR_FAILED')
      }
      if (run.error !== undefined) throw ToolError.respondToModel(run.error.message, run.error.code)
      const result: JsonValue = run.result ?? null
      if (byteLength(JSON.stringify(result)) > limits.maxResultBytes) {
        const message = `the result exceeds ${String(limits.maxResultBytes)} bytes`
        throw ToolError.respondToModel(message, 'PROGRAM_RESULT_TOO_LARGE')
      }
      return run.logs.length === 0 ? { result } : { result, logs: [...run.logs] }
    },
  })
}
