/** Session input admission, with lifecycle prompt inspection when hooks are bound. */

import { appendInspectedPrompt } from '../../hooks/adapters.ts'
import { userMessage } from './common.ts'
import type { SessionRunHost, SessionRunLedger } from './run-host.ts'
import type { AgentInput, AgentInvocationOptions } from './types.ts'

export function appendSessionInput(
  host: SessionRunHost, input: AgentInput | undefined, ledger: SessionRunLedger,
  rewritten?: ReturnType<typeof userMessage>,
): void {
  if (input === undefined) return
  const message = rewritten ?? userMessage(input)
  if (host.definition.memory.autoCaptureObjective) {
    const operation = ledger.startOperation('memory', { data: { action: 'capture-objective' } })
    try { host.currentMemory.captureOriginalObjective(message); ledger.endOperation(operation, 'success') }
    catch (error) { ledger.endOperation(operation, 'error', { error }); throw error }
  }
  if (rewritten === undefined) host.currentHistory.append({ kind: 'user', message })
  else appendInspectedPrompt(host.currentHistory, rewritten)
}

export async function beginSessionLifecycle(
  host: SessionRunHost, input: AgentInput | undefined, invocation: AgentInvocationOptions,
): Promise<void> {
  const task = input === undefined || host.lifecycle.scope?.identity.agentId === undefined
    ? undefined : userMessage(input).content.flatMap(block => block.type === 'text' ? [block.text] : []).join('\n')
  const initialModel = host.runtime() === undefined ? undefined : host.callConfig()
  await host.lifecycle.begin(host.callConfig(invocation), task, initialModel)
}

export async function appendLifecycleInput(
  host: SessionRunHost, input: AgentInput | undefined, ledger: SessionRunLedger,
): Promise<void> {
  await host.lifecycle.inspectStoredPrompts()
  if (input !== undefined) appendSessionInput(host, input, ledger, await host.lifecycle.prompt(userMessage(input)))
}
