import { defineTool, experimentalNestedToolPort, ToolError } from '@alvin0/ai-agent-sdk-core/agent'
import { createProgramTool, DEFAULT_PROGRAM_LIMITS } from '../../../../samples/programmatic-tools/program-tool.ts'
import { quickjs } from './quickjs.ts'
import type { CodeModeExecutor } from './executor.ts'

export function adaptedTool(options: Parameters<typeof createProgramTool>[0], executor: CodeModeExecutor = quickjs(options)) {
  const shell = createProgramTool(options)
  const limits = { ...DEFAULT_PROGRAM_LIMITS, ...options.limits }
  return defineTool({ ...shell, async execute({ code }: {code: string}, context) {
    const bridge = experimentalNestedToolPort(context)
    if (!bridge) throw ToolError.respondToModel('program execution is not enabled for this session', 'PROGRAM_NOT_GRANTED')
    const run = await executor.execute({code, limits, signal: context.signal, catalog: bridge.catalog()}, bridge)
    if (run.error) throw ToolError.respondToModel(run.error.message, run.error.code)
    return {result: run.result!}
  } })
}
