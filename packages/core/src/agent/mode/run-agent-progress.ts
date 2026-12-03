import { AGENT_CONTROL_TOOLS } from './control-tools.ts'
import type { JsonObject } from '../../primitives/index.ts'
import type { AgentRunEvent, CompletionSubmission, DeepState, RunAgentOptions } from './run-agent.ts'

import { completionFromResult } from './run-agent-support.ts'
import type { ToolCatalog } from '../tool/registry.ts'
import {
  ModeFact, ProgressDecision, agentModeProgressGate, observeModeFact, validCompletionSubmission,
} from './support/policy.ts'

export type AgentTurnProgress = {
  options: RunAgentOptions; state: DeepState; tools: ToolCatalog | undefined
  stepCalls: string[]; completionCandidate: CompletionSubmission | undefined
}

function invalidateCompletionAfterTool(progress: AgentTurnProgress, mark: boolean): void {
  if (mark) progress.state.completionInvalidated = 'tool'
  progress.state.completion = undefined
  progress.state.unverifiedAnswers = 0
}

type ToolFacts = {
  event: Extract<AgentRunEvent, { type: 'tool-result' }>
  progress: AgentTurnProgress
}

type SuccessfulResult = Extract<ToolFacts['event']['result'], { readonly isError: false }>

function submissionValue(event: ToolFacts['event']): JsonObject | undefined {
  return (event.result as SuccessfulResult).value as JsonObject | undefined
}

const toolFacts = {
  [ModeFact.dispatched]: ({ event }: ToolFacts) => event.dispatched !== false,
  [ModeFact.isSubmission]: ({ event }: ToolFacts) => event.call.toolName === AGENT_CONTROL_TOOLS.complete,
  [ModeFact.completionExempt]: ({ progress, event }: ToolFacts) =>
    progress.tools?.get(event.call.toolName)?.completionExempt === true,
  [ModeFact.hasCompletion]: ({ progress }: ToolFacts) => progress.state.completion !== undefined,
  [ModeFact.submissionError]: ({ event }: ToolFacts) => event.result.isError,
  [ModeFact.accepted]: ({ event }: ToolFacts) => submissionValue(event)?.accepted === true,
}

export function processAgentToolResult(
  event: Extract<AgentRunEvent, { type: 'tool-result' }>, progress: AgentTurnProgress,
): void {
  const performed = event.dispatched !== false
  if (performed) progress.stepCalls.push(event.call.toolName)
  const input = { event, progress }
  const read = (fact: number) => observeModeFact(toolFacts, input, fact)
  const action = agentModeProgressGate(false, read)
  if (action !== ProgressDecision.ignore) {
    invalidateCompletionAfterTool(progress, action === ProgressDecision.invalidateCompletion)
  }
  if (agentModeProgressGate(true, read) === ProgressDecision.apply) {
    progress.completionCandidate = completionFromResult(submissionValue(event))
  }
}

export function processAgentTurnProgress(event: AgentRunEvent, progress: AgentTurnProgress): void {
  if (event.type === 'step-start') { progress.stepCalls = []; progress.completionCandidate = undefined; return }
  if (event.type === 'tool-result') { processAgentToolResult(event, progress); return }
  if (event.type !== 'step-end' || progress.completionCandidate === undefined) return
  if (!validCompletionSubmission(
    () => progress.stepCalls.filter(name => name === AGENT_CONTROL_TOOLS.complete).length === 1,
    () => progress.stepCalls.every(name => name === AGENT_CONTROL_TOOLS.complete
      || progress.tools?.get(name)?.completionExempt === true),
  )) return
  progress.state.completion = progress.completionCandidate
  progress.state.completionSeq = progress.options.history.entries().length
  progress.state.completionInvalidated = undefined
}
