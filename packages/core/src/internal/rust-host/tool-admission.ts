import { bindToolMethod, captured } from '../../agent/tool/callback-binding.ts'
import type { ToolDefinition } from '../../agent/tool/definition.ts'
import { isGeneratedControl, markControl } from '../../agent/tool/generated-control.ts'
import { markCapturedOutputSchema } from '../../agent/tool/output-schema-tree.ts'
import { reflection } from '../../agent/tool/schema-snapshot.ts'
import { requireToolRuntime, toolPolicy } from '../../agent/tool/rust-tool.ts'
import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import { TOOL_REGISTRY_ERROR_CODES } from '../../agent/tool/config.ts'

function invalid(cause?: unknown) {
  const { message, code } = toolPolicy<{message: string; code: string}>('definitionError', null)
  return new AgentSdkError(message, code, cause === undefined ? undefined : { cause })
}

const hooks = { captured, isGeneratedControl, bindToolMethod, invalid, markCapturedOutputSchema, markControl }

export function admitTool<A>(source: ToolDefinition<A>): ToolDefinition<A> {
  try {
    return requireToolRuntime().coreJsGlue('hostHelpers', ['admitTool', [source, reflection], hooks]) as ToolDefinition<A>
  } catch (cause) {
    throw cause instanceof AgentSdkError && cause.code === TOOL_REGISTRY_ERROR_CODES.INVALID_TOOL ? cause : invalid(cause)
  }
}
