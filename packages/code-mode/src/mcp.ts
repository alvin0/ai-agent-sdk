import { experimentalCreateProgramHost, ToolError, ToolRegistry } from '@alvin0/ai-agent-sdk-core/tools'
import type { ExperimentalProgramHostOptions, ToolCatalog } from '@alvin0/ai-agent-sdk-core/tools'
import { renderCodeModeTypes } from './render-types.ts'
import { createProgramTool, type CodeModeToolOptions } from './tool.ts'

export interface ExperimentalMcpCodeOptions extends ExperimentalProgramHostOptions,
  Pick<CodeModeToolOptions, 'executor' | 'name' | 'limits' | 'prelude'> {}

/** A single MCP-facing tool. Sources are snapshotted independently for discovery and execution. */
export function experimentalMcpCodeTools(options: ExperimentalMcpCodeOptions): ToolCatalog {
  const program = createProgramTool({ ...options, name: options.name ?? 'code' }, true)
  const host = experimentalCreateProgramHost(program, options)
  const catalog = new ToolRegistry()
  catalog.register({
    name: program.name, description: program.description, parameters: program.parameters,
    async execute(args, context) {
      const result = await host.run(args, context)
      if (result.isError) throw ToolError.respondToModel(result.error.message, result.error.code)
      return result.value
    },
  })
  const view = catalog.view({ allow: [program.name] })
  const callStyle = options.executor.callStyle ?? 'await'
  return Object.freeze({
    get: view.get.bind(view), has: view.has.bind(view), names: view.names.bind(view),
    executionMode: view.executionMode.bind(view),
    schemas() {
      const declarations = renderCodeModeTypes(host.descriptors(), { callStyle })
      return [{ name: program.name, description: program.description + '\n' + declarations,
        parameters: { ...program.parameters, description: declarations } }]
    },
  })
}
