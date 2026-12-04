import type { TurnState } from './state.ts'
import type { TurnOutcome } from '../types.ts'
import { openFinalizeWindow } from './finalize-window.ts'
import { preserveFinalizedAnswer } from './finalized-answer.ts'
import { buildTurnOutcome, continueBeforeCompletion } from './outcome.ts'
import { ensureTerminalAnswer, hasUnansweredUserInput } from './terminal-answer.ts'
import { turnStepsAvailable } from './turn-limits.ts'
import { isUsageReportRow } from '../../../observation/usage-report-rows.ts'

export function beginFinalizeWindow(state: TurnState) {
  if (state.options.finalize === undefined) return false
  const window = openFinalizeWindow({ ...state,
    finalizeSteps: state.bounds.finalizeSteps, workStep: state.workSteps() })
  if (window === undefined) return false
  state.finalizePromptSeq = window.promptSeq
  state.finalizeOrigin = window.origin
  state.finalizeReason = window.budget
  state.forcedText = state.text
  state.forcedMessage = window.message
  state.finalizeUntil = window.until
  state.reason = undefined
  return true
}

async function finalizedOutcome(state: TurnState): Promise<TurnOutcome | undefined> {
  state.reason ??= state.signal.aborted
    ? { kind: 'aborted' }
    : { kind: 'budget-exhausted', budget: 'steps', forcedFinalAnswer: false }
  if (state.finalizeOrigin !== undefined) {
    const finalized = await preserveFinalizedAnswer({ ...state,
      reason: state.reason, finalizeOrigin: state.finalizeOrigin })
    state.text = finalized.text
    state.reason = finalized.reason
  }
  const hooks = state.options.hooks
  const beforeCompletion = hooks !== undefined && (Object.hasOwn(hooks, 'beforeCompletion')
    || Object.hasOwn(Object.prototype, 'beforeCompletion'))
  return !beforeCompletion && state.modelCallReports.every(isUsageReportRow) ? undefined : terminalCandidate(state)
}

export function canContinueWork(state: TurnState): boolean {
  return turnStepsAvailable(state.reason?.kind === 'completed', state.workSteps(), state.maxSteps, false)
    && state.admissionStop() === undefined
}

export async function completionCandidate(state: TurnState):
Promise<{ action: 'yield'; candidate: TurnOutcome } | { action: 'end' | 'continue' }> {
  const candidate = await finalizedOutcome(state)
  if (!canContinueWork(state) || !state.options.hooks?.beforeCompletion) return { action: 'end' }
  const outcome = candidate ?? terminalCandidate(state)
  const action = await continueBeforeCompletion(state.options, state.signal, outcome)
  if (action === 'continue') state.reason = undefined
  return action === 'yield' ? { candidate: outcome, action } : { action }
}

export function terminalCandidate(state: TurnState): TurnOutcome {
  const reason = state.reason
  if (reason === undefined) throw new Error('Turn reached completion without a reason')
  const { text, steps, toolCalls, modelCallReports, traceId } = state
  return buildTurnOutcome({ reason, text, steps, toolCalls, modelCallReports, traceId })
}

export function needsTerminalRecheck(state: TurnState, canContinue: boolean): boolean {
  // A hook may accept steering after the first terminal check.
  return !canContinue && hasUnansweredUserInput(state.options.history)
}

export async function recheckTerminalAnswer(state: TurnState): Promise<TurnOutcome> {
  await ensureTerminalAnswer(state)
  return terminalCandidate(state)
}
