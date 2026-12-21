import { captured } from '../../agent/tool/callback-binding.ts'
import { TOOL_REGISTRY_ERROR_CODES } from '../../agent/tool/config.ts'
import { isGeneratedControl } from '../../agent/tool/generated-control.ts'
import { requireToolRuntime, toolPolicy } from '../../agent/tool/rust-tool.ts'
import { AgentSdkError } from '../../errors/agent-sdk-error.ts'

export function invalid(cause?: unknown) {
  const { message, code } = toolPolicy<{message: string; code: string}>('definitionError', null)
  return new AgentSdkError(message, code, cause === undefined ? undefined : { cause })
}
export function definitionFailure(cause: unknown) {
  return cause instanceof AgentSdkError && cause.code === TOOL_REGISTRY_ERROR_CODES.INVALID_TOOL ? cause : invalid(cause)
}
function own(source: object, key: string, optional = false): unknown {
  const descriptor = Object.getOwnPropertyDescriptor(source, key)
  if (!descriptor && optional) return undefined
  if (!descriptor || !('value' in descriptor)) throw invalid()
  return descriptor.value
}
export function definitionHeader(source: object) {
  if (captured.has(source) && isGeneratedControl(source)) return { kind: 'reuse' as const }
  if (source === null || (typeof source !== 'object' && typeof source !== 'function')) throw invalid()
  const name = own(source, 'name')
  const description = own(source, 'description')
  if (typeof name !== 'string' || typeof description !== 'string') throw invalid()
  return { kind: 'capture' as const, name, description, parameters: own(source, 'parameters'),
    outputSchema: own(source, 'experimentalOutputSchema', true) }
}
export function admitScalars(name: string, description: string, fields: Record<string, unknown>) {
  const runtime = requireToolRuntime() as ReturnType<typeof requireToolRuntime> & {
    admitTool(name: string, description: string, duration?: number, tokens?: number): number
  }
  const deadline = runtime.admitTool(name, description, fields.timeoutMs as number | undefined, fields.maxOutputTokens as number | undefined)
  if (deadline < 0) throw invalid()
  return deadline || undefined
}
