import { History } from '../../../../packages/core/src/agent-public.ts'
import { newDeepState } from '../../../../packages/core/src/agent/mode/mode-catalog.ts'
import { processAgentTurnProgress } from '../../../../packages/core/src/agent/mode/run-agent-progress.ts'
import type { AgentRunEvent, RunAgentOptions } from '../../../../packages/core/src/agent/mode/run-agent.ts'
import { parseCompletion } from '../../../../packages/core/src/agent/mode/support/completion.ts'

export const submissions = [
  null, {}, { summary: ' ', evidence: ['verified'] },
  { summary: 'checked', evidence: [1] }, { summary: 'checked', evidence: ['\uFEFF\u00A0'] },
  { summary: ' checked ', evidence: [] }, { summary: ' checked ', evidence: [' verified ', '😀'] },
]

export function replayCompletion(input: unknown) {
  try { return { result: parseCompletion(input) } }
  catch (error) { return { error: (error as Error).message } }
}

export const progressCases = [
  ['submit_result', 'step-end', 'undispatched', 'work'],
  ['submit_result', 'submit_result', 'step-end'],
  ['work', 'submit_result', 'step-end', 'step-start', 'submit_result', 'step-end'],
] as const

export function replayProgress(input: typeof progressCases[number]) {
  const state = newDeepState()
  const progress = {
    options: { history: new History() } as RunAgentOptions,
    state, tools: undefined, stepCalls: [], completionCandidate: undefined,
  }
  const states = []
  for (const action of input) {
    const event = action === 'step-start' || action === 'step-end' ? { type: action } : {
      type: 'tool-result', dispatched: action !== 'undispatched', call: { toolName: action },
      result: { isError: false, value: { accepted: true, summary: 'checked', evidence: [] } },
    }
    processAgentTurnProgress(event as AgentRunEvent, progress)
    states.push({ completion: state.completion ?? null, invalidated: state.completionInvalidated ?? null,
      count: state.unverifiedAnswers })
  }
  return { input, states }
}
