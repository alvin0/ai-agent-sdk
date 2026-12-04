import { UNCHANGED_ANSWER_MARKER } from '../loop/control-text.ts'
import { MarkerTest, matchesAnswerMarker } from './support/marker-text.ts'
import { AGENT_CONTROL_TOOLS } from './control-tools.ts'
import { createUserMessage } from '../../message/index.ts'
import { type RunAgentOptions, type DeepState } from './run-agent.ts'
import type { TurnEndDecision, TurnHooks } from '../loop/types.ts'
import { keptAnswerOutcome } from './run-agent-support.ts'
import { DeepModeDecision, ModeFact, deepModeDecision, observeModeFact } from './support/policy.ts'

export const UNVERIFIED_ANSWER_LIMIT = 3

function appendOrphanMarkerPrompt(history: RunAgentOptions['history']): void {
  history.append({ kind: 'user', message: createUserMessage({
    source: { kind: 'app', producer: 'deep-mode-self-check' },
    content: [{ type: 'text',
      text: 'There is no earlier answer in this run eligible for ' + UNCHANGED_ANSWER_MARKER
        + ' to keep. A new user or delegated task after the earlier answer makes it ineligible too. '
        + 'Reply with the answer itself now, in the requested format.',
    }],
  }) })
}

function invalidationNotice(state: DeepState): string {
  if (state.completionInvalidated === undefined) return ''
  if (state.completionInvalidated === 'input') {
    return 'Your previously accepted submission is no longer current because a new user request or delegated task '
      + 'arrived afterwards. Review the latest input and call ' + AGENT_CONTROL_TOOLS.complete
      + ' again when complete; '
      + 'the old instruction not to resubmit no longer applies. '
  }
  return 'Your previously accepted submission is no longer current because you called another substantive tool '
    + 'afterwards. Review the later tool results and call ' + AGENT_CONTROL_TOOLS.complete + ' again when complete; '
    + 'the old instruction not to resubmit no longer applies. '
}

function appendSelfCheckPrompt(history: RunAgentOptions['history'], state: DeepState): void {
  const text = invalidationNotice(state)
    + `Self-check required: this run has no accepted current self-check. Acceptance `
    + `recorded in an earlier run does not complete this request or follow-up; an earlier `
    + `instruction not to resubmit applied only to that earlier run. Compare the current `
    + `result against the user's objective and every constraint. If anything is missing, `
    + `continue with tools. If blocked and request_user_input is available, ask the user. `
    + `Only when the work is actually complete, call ${AGENT_CONTROL_TOOLS.complete}. Keep `
    + `verification in that tool call and then deliver the current user or assigned task's `
    + `requested output in its original format. This reminder does not change the task or `
    + `request a process report. Rephrasing a completion claim without submitting does not `
    + `satisfy this gate.`
  history.append({ kind: 'user', message: createUserMessage({
    source: { kind: 'app', producer: 'deep-mode-self-check' },
    content: [{ type: 'text', text }],
  }) })
}

type DeepEndFacts = {
  context: Parameters<NonNullable<TurnHooks['onTurnEnd']>>[0]
  state: DeepState
  decision: TurnEndDecision | void | undefined
}

const hookFacts = {
  [ModeFact.yieldOverride]: ({ decision }: DeepEndFacts) => decision?.kind === 'yield',
  [ModeFact.continueWithContext]: ({ decision }: DeepEndFacts) => decision?.kind === 'continue'
    && (!Array.isArray(decision.messages) || decision.messages.length > 0),
  [ModeFact.completed]: ({ context }: DeepEndFacts) => context.outcome.reason.kind === 'completed',
  [ModeFact.canContinue]: ({ context }: DeepEndFacts) => context.canContinue,
  [ModeFact.hasCompletion]: ({ state }: DeepEndFacts) => state.completion !== undefined,
  [ModeFact.hasDraft]: ({ state }: DeepEndFacts) => state.draftAnswer !== undefined,
  [ModeFact.alreadyNudged]: ({ state }: DeepEndFacts) => state.orphanMarkerNudged,
  [ModeFact.markerReply]: ({ state }: DeepEndFacts) => state.markerReply,
  [ModeFact.markerText]: ({ context }: DeepEndFacts) => matchesAnswerMarker(context.outcome.text, MarkerTest.exact),
  [ModeFact.userAborted]: ({ state }: DeepEndFacts) => state.userAborted,
  [ModeFact.incrementAnswers]: ({ state }: DeepEndFacts) => {
    state.unverifiedAnswers++
    return state.unverifiedAnswers
  },
  [ModeFact.hasText]: ({ context }: DeepEndFacts) => context.outcome.text.trim() !== '',
}

export function deepHooks(
  userHooks: TurnHooks | undefined, history: RunAgentOptions['history'], state: DeepState,
): TurnHooks {
  return {
    ...userHooks,
    onTurnEnd: async context => {
      const draftSeq = history.entries().length
      const outcome = keptAnswerOutcome(context.outcome, state)
      const decision = await userHooks?.onTurnEnd?.(outcome === context.outcome ? context : { ...context, outcome })
      const input = { context, state, decision }
      const action = deepModeDecision(fact => observeModeFact(hookFacts, input, fact), UNVERIFIED_ANSWER_LIMIT)
      if (action === DeepModeDecision.honorHook) return decision
      if (action === DeepModeDecision.nudgeOrphan) {
        state.orphanMarkerNudged = true
        appendOrphanMarkerPrompt(history)
        return
      }
      if (action === DeepModeDecision.ignore) return
      if (action === DeepModeDecision.promptWithDraft) {
        state.draftAnswer = context.outcome.text
        state.draftSeq = draftSeq
      }
      appendSelfCheckPrompt(history, state)
      return undefined
    },
  }
}
