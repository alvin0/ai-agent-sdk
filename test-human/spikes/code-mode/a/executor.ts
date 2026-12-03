import type { ExperimentalNestedToolDescriptor, ExperimentalNestedToolPort } from '@alvin0/ai-agent-sdk-core/agent'
import type { JsonValue } from '@alvin0/ai-agent-sdk-core/tools'
import type { ProgramExecutorLimits } from '../../../../samples/programmatic-tools/program-tool.ts'

export interface CodeModeRequest {
  readonly code: string
  readonly catalog: readonly ExperimentalNestedToolDescriptor[]
  readonly limits: ProgramExecutorLimits
  readonly prelude?: string
  readonly signal: AbortSignal
}
export interface CodeModeRunResult {
  readonly result?: JsonValue
  readonly error?: { readonly code: string; readonly message: string }
  readonly logs: readonly string[]
}
export type Bridge = Pick<ExperimentalNestedToolPort, 'call' | 'load'>
export interface CodeModeExecutor {
  readonly id: string
  execute(request: CodeModeRequest, bridge: Bridge): Promise<CodeModeRunResult>
  close?(): Promise<void>
}

