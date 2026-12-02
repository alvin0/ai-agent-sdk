import { experimentalCreateProgramHost, ToolError, ToolRegistry } from '@alvin0/ai-agent-sdk-core/tools'
import type { ExperimentalProgramHostOptions, ToolCatalog } from '@alvin0/ai-agent-sdk-core/tools'
import { renderCodeModeTypes } from './render-types.ts'
import { createProgramTool, type CodeModeToolOptions } from './tool.ts'

export interface ExperimentalMcpCodeOptions extends ExperimentalProgramHostOptions,
  Pick<CodeModeToolOptions, 'executor' | 'description' | 'name' | 'limits' | 'prelude'> {}

/** A single MCP-facing tool. Each request shares its catalog between registration and execution. */
export function experimentalMcpCodeTools(options: ExperimentalMcpCodeOptions): ToolCatalog {
  const encoder = new TextEncoder()
  const limit = 16 * 1024
  if (encoder.encode(options.description).length > limit) {
    throw new TypeError('MCP code tool description exceeds 16 KiB')
  }
  const program = createProgramTool({ ...options, name: options.name ?? 'code' }, true)
  const room = limit - encoder.encode(program.description).length
  const host = experimentalCreateProgramHost(program, options)
  const callStyle = options.executor.callStyle ?? 'await'
  function view(bound: Pick<typeof host, 'descriptors' | 'run'>): ToolCatalog {
    const catalog = new ToolRegistry()
    catalog.register({
      name: program.name, description: program.description, parameters: program.parameters,
      async execute(args, context) {
        try {
          const result = await bound.run(args, context)
          if (result.isError) throw ToolError.respondToModel(result.error.message, result.error.code)
          return result.value
        } catch (error) {
          if (error instanceof ToolError && error.disposition === 'respond-to-model') throw error
          throw ToolError.respondToModel('The program call failed')
        }
      },
    })
    return {
      get: catalog.get.bind(catalog), has: catalog.has.bind(catalog), names: catalog.names.bind(catalog),
      executionMode: catalog.executionMode.bind(catalog),
      schemas() {
        const maxBytes = Math.max(0, room - 1)
        let declarations: string
        try { declarations = renderCodeModeTypes(bound.descriptors(), { callStyle, maxBytes }) }
        catch (error) {
          if (!(error instanceof ToolError) || error.code !== 'PROGRAM_GRANT_TOO_LARGE') throw error
          declarations = encoder.encode(error.message).length <= maxBytes ? error.message : ''
        }
        const description = declarations ? program.description + '\n' + declarations : program.description
        return [{ name: program.name, description,
          parameters: { ...program.parameters, description: declarations } }]
      },
    }
  }
  return Object.freeze({ ...view(host), experimentalForRequest: (signal: AbortSignal) => view(host.snapshot(signal)) })
}
