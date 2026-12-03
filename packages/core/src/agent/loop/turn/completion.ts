import type { TurnState } from './state.ts'
import type { TurnOutcome } from '../types.ts'
import { openFinalizeWindow } from './finalize-window.ts'
import { preserveFinalizedAnswer } from './finalized-answer.ts'
import { buildTurnOutcome, continueBeforeCompletion } from './outcome.ts'
import { ensureTerminalAnswer, hasUnansweredUserInput } from './terminal-answer.ts'
import { turnStepsAvailable } from './turn-limits.ts'

export function beginFinalizeWindow(state: TurnState) {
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

async function finalizedOutcome(state: TurnState) {
  state.reason ??= state.signal.aborted
    ? { kind: 'aborted' }
    : { kind: 'budget-exhausted', budget: 'steps', forcedFinalAnswer: false }
  if (state.finalizeOrigin !== undefined) {
    const finalized = await preserveFinalizedAnswer({ ...state,
      reason: state.reason, finalizeOrigin: state.finalizeOrigin })
    state.text = finalized.text
    state.reason = finalized.reason
  }
  return buildTurnOutcome({ ...state, reason: state.reason })
}

export function canContinueWork(state: TurnState): boolean {
  return turnStepsAvailable(state.reason?.kind === 'completed', state.workSteps(), state.maxSteps, false)
    && state.admissionStop() === undefined
}

export async function completionCandidate(state: TurnState) {
  const candidate = await finalizedOutcome(state)
  const action = canContinueWork(state) && state.options.hooks?.beforeCompletion
    ? await continueBeforeCompletion(state.options, state.signal, candidate) : 'end'
  if (action === 'continue') state.reason = undefined
  return { candidate, action }
}

export function terminalCandidate(state: TurnState): TurnOutcome {
  const reason = state.reason
  if (reason === undefined) throw new Error('Turn reached completion without a reason')
  return buildTurnOutcome({ ...state, reason })
}

export function needsTerminalRecheck(state: TurnState, canContinue: boolean): boolean {
  // A hook may accept steering after the first terminal check.
  return !canContinue && hasUnansweredUserInput(state.options.history)
}

export async function recheckTerminalAnswer(state: TurnState): Promise<TurnOutcome> {
  await ensureTerminalAnswer(state)
  return terminalCandidate(state)
}
