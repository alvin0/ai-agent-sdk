import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import { callSyncEffect, type SyncPolicy } from './policy.ts'
import { getRustRuntime } from '../rust-runtime/index.ts'

export function requireAgentRuntime() {
  const runtime = getRustRuntime()
  if (typeof runtime?.agentPolicy !== 'function') {
    throw new Error('The @alvin0/ai-agent-sdk-core package requires the Rust runtime')
  }
  return runtime
}

export type AgentEffect = (kind: string, payload: unknown) => unknown

export function agentPolicy<T>(operation: string, input: unknown, effect?: AgentEffect): T {
  return syncAgentPolicy(requireAgentRuntime().agentPolicy, operation, input, effect)
}

export function syncAgentPolicy<T>(
  dispatch: SyncPolicy, operation: string, input: unknown, effect?: AgentEffect,
): T {
  return callSyncEffect(dispatch, operation, input,
    effect ?? (kind => requireAgentRuntime().coreJsGlue('unexpectedAgentEffect', [kind])),
    error => error.name === 'AgentSdkError' ? new AgentSdkError(error.message, error.code!) : undefined)
}
