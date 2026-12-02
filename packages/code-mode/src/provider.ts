import type { ExperimentalCodeModeProvider } from '@alvin0/ai-agent-sdk-core'
import { createCodeModeTool, resolveCodeModeLimits, type CodeModeToolOptions } from './tool.ts'

/** Supply shared executor infrastructure to a runtime or a single agent. */
export function codeMode(options: Pick<CodeModeToolOptions, 'executor' | 'limits' | 'prelude' | 'types'>):
ExperimentalCodeModeProvider {
  const { executor, prelude, types } = options
  const limits = Object.freeze({ ...resolveCodeModeLimits(options.limits) })
  return Object.freeze({
    id: executor.id, limits,
    createTool(input: Parameters<ExperimentalCodeModeProvider['createTool']>[0]) {
      const helpers = input.prelude ?? prelude
      return createCodeModeTool({ executor, name: input.name, limits: { ...limits, ...input.limits },
        ...helpers === undefined ? {} : { prelude: helpers }, ...types === undefined ? {} : { types } })
    },
  })
}
