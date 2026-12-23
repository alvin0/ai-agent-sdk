import { bindToolMethod, captured } from '../../agent/tool/callback-binding.ts'
import type { ToolDefinition } from '../../agent/tool/definition.ts'
import { isGeneratedControl, markControl } from '../../agent/tool/generated-control.ts'
import { markCapturedOutputSchema } from '../../agent/tool/output-schema-tree.ts'
import { reflection } from '../../agent/tool/schema-snapshot.ts'
import { requireToolRuntime } from '../../agent/tool/rust-tool.ts'
import { AgentSdkError } from '../../errors/agent-sdk-error.ts'

const hooks = { captured, isGeneratedControl, bindToolMethod, AgentSdkError, markCapturedOutputSchema, markControl }

export function admitTool<A>(source: ToolDefinition<A>): ToolDefinition<A> {
  return requireToolRuntime().coreJsGlue('hostHelpers', ['admitTool', [source, reflection], hooks]) as ToolDefinition<A>
}
