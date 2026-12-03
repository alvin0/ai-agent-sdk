import { defineTool, experimentalNestedToolPort, ToolError } from '@alvin0/ai-agent-sdk-core/agent'
import type { ExperimentalNestedToolDescriptor, ToolDefinition } from '@alvin0/ai-agent-sdk-core/agent'
import { countedBridge, programFailure, programOutput } from './output.ts'
import { renderCodeModeTypes } from './render-types.ts'
import { DEFAULT_CODE_MODE_LIMITS, type CodeModeExecutor, type CodeModeLimits } from './types.ts'

export const DEFAULT_CODE_MODE_TOOL_NAME = 'run_code'

function programSurface(executor: CodeModeExecutor) {
  const callStyle = executor.callStyle ?? 'await'
  const prefix = callStyle === 'direct' ? '' : 'await '
  const kind = callStyle === 'direct' ? 'synchronous' : 'async'
  const call = prefix + 'tools.name(args)'
  const body = `Body of a ${kind} JavaScript function. Use ${call} and end with return.`
  const description = [
    `Run a short ${kind} JavaScript function body. Call tools with \`${call}\`.`,
    'For an unknown output shape, first return a small sample such as `return rows[0]`.',
    'Then filter, join and count inside the program. Never return bulk data to count yourself.',
    `TOOLS lists granted tools and schemas. Use \`${prefix}callTool(name, args)\` for dynamic names.`,
    `\`${prefix}callToolResult(name, args, { retain: true })\` can return a handle.`,
    `\`${prefix}loadResult(handle)\` reads it back later this turn.`,
    'End with `return <json>` and return only the final answer.',
  ].join('\n')
  const context = (catalog: readonly ExperimentalNestedToolDescriptor[]) =>
    `Call these tools inside the program with ${call}.\n` + renderCodeModeTypes(catalog, { callStyle })
  return { description, body, context }
}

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
    if ((key === 'wallMs' || key === 'cpuMs') && value > 2_147_483_647) {
      throw new RangeError(`code mode limit ${key} must be at most 2147483647 ms`)
    }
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
  return createProgramTool(options, false)
}

export function createProgramTool(options: CodeModeToolOptions, resultOnly: boolean): ToolDefinition {
  const { executor, prelude } = options
  if (typeof executor?.execute !== 'function' || typeof executor.id !== 'string') {
    throw new TypeError('createCodeModeTool requires an executor with an id and execute()')
  }
  const limits = resolveCodeModeLimits(options.limits)
  const surface = programSurface(executor)
  return defineTool({
    name: options.name ?? DEFAULT_CODE_MODE_TOOL_NAME,
    description: options.description ?? surface.description,
    ...options.types === false ? {} : {
      experimentalProgramContext: surface.context,
    },
    parameters: {
      type: 'object',
      properties: {
        code: { type: 'string', description: surface.body },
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
      const catalog = port.catalog()
      const { bridge, counts } = countedBridge(port, catalog)
      let run
      try {
        run = await executor.execute({
          code: args.code, catalog, limits, signal: context.signal,
          ...port.experimentalOnWait ? { waits: port.experimentalOnWait.bind(port) } : {},
          ...prelude === undefined ? {} : { prelude },
        }, bridge)
      } catch {
        run = { logs: [], error: { code: 'EXECUTOR_FAILED', message: 'the code executor failed' } }
      }
      const output = programOutput(run, limits, Array.from(counts.values(), count => ({ ...count })))
      if (output.error !== undefined) {
        if (resultOnly) throw ToolError.respondToModel(output.error.message, output.error.code)
        throw programFailure(output)
      }
      if (resultOnly) return { result: output.result! }
      return output
    },
  })
}
