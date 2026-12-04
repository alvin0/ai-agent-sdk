import type { modelRound } from './model-round.ts'
import { requestModelRound } from './request-round.ts'
import { accountingUsageStop } from './usage-stop.ts'
import { remindTurnBudgets } from './budget-reminders.ts'
import { prepareDispatch } from './dispatch-preparation.ts'
import { recordToolResults } from './tool-progress.ts'
import { remindToolBudget } from './tool-budget-reminders.ts'
import { processModelRound } from './round-decision.ts'
import { warnToolCycle } from './tool-warnings.ts'
import { assessExhaustion } from './exhaustion.ts'
import { dispatchRoundTools } from './dispatch-scheduler.ts'
import { roundUsageStop, roundPhase } from './round-commit.ts'
import { forceAnswer } from './final-round.ts'
import { toolRoundPolicy, ToolRoundPolicy } from './tool-round-policy.ts'
import { turnStepsAvailable } from './turn-limits.ts'

import { runOptionalHook } from './hooks.ts'
import type { TurnState } from './state.ts'

type Round = Awaited<ReturnType<typeof modelRound>>
type Prepared = ReturnType<typeof prepareDispatch>
type Scheduled = Awaited<ReturnType<typeof dispatchRoundTools>>

export async function prepareWorkRound(state: TurnState): Promise<boolean> {
  state.reason = state.admissionStop()
  if (state.reason !== undefined) return false
  if (state.steps > 0 && state.finalizeUntil === undefined && state.timeSpent() >= state.maxTurnDurationMs) {
    state.reason = state.bounds.onExhausted === 'stop'
      ? { kind: 'budget-exhausted', budget: 'time', forcedFinalAnswer: false }
      : await forceAnswer(state.finalContext, 'time', false)
    return false
  }
  remindTurnBudgets(state)
  if (state.contextSections !== undefined) {
    await state.contextSections.reconcile(state.steps, state.contextTouches, state.signal)
    state.contextTouches = []
  }
  return true
}

export async function requestRound(state: TurnState) {
  const step = state.steps + 1
  const { options, signal, emit, emitMaintenance, root, turn, dedicatedFinalOutput, finalContext, workSteps } = state
  const round = await requestModelRound(state, { options, signal, emit, emitMaintenance, root, turn, step,
    phase: roundPhase(options, dedicatedFinalOutput), position: state.position() })
  state.steps++
  if (round.report !== undefined) state.modelCallReports.push(round.report)
  state.usageStop = roundUsageStop(state.options, round)
  const decision = await processModelRound({ finalContext, workSteps, dedicatedFinalOutput, usageStop: state.usageStop,
    limit: state.finalizeUntil ?? state.maxSteps }, round, step)
  return { step, round, decision }
}

function recordDispatch(state: TurnState, round: Round, prepared: Prepared, scheduled: Scheduled) {
  // Results commit in model order; a short list means the scheduler is unwinding.
  if (state.contextSections !== undefined && scheduled.results.length === round.calls.length) {
    state.contextTouches.push(...round.calls.map((call, index) => ({
      toolName: call.toolName, rawArguments: call.rawArguments, failed: scheduled.results[index]?.isError ?? true,
    })))
  }
  state.toolCalls += scheduled.budgeted
  const { toolCalls, budgetReminders, budgetRemindersSent, overBudgetNoticesSent, appendBudgetNotice } = state
  const reminders = { toolCalls, budgetReminders, budgetRemindersSent, overBudgetNoticesSent, appendBudgetNotice,
    maxToolCalls: state.bounds.maxToolCalls, budgetIsAWall: prepared.budgetIsAWall }
  remindToolBudget(reminders)
  state.budgetRemindersSent = reminders.budgetRemindersSent
  state.overBudgetNoticesSent = reminders.overBudgetNoticesSent
}

function recordProgress(state: TurnState, round: Round, prepared: Prepared, scheduled: Scheduled) {
  state.actionSteps.push(prepared.actionPattern)
  const { options, bounds, consecutiveErrors, lastRepeat, successfulCalls } = state
  const progress = { options, bounds, consecutiveErrors, lastRepeat, successfulCalls,
    repeatedLimit: prepared.repeatedLimitBeforeDispatch }
  recordToolResults(progress, round.calls, scheduled.results, prepared.keys)
  state.consecutiveErrors = progress.consecutiveErrors
  state.lastRepeat = progress.lastRepeat
  warnToolCycle(state.options, prepared.projectedCycle, state.bounds.toolCycleWarningAt)
  return progress.repeatedLimit
}

function dispatchedStop(state: TurnState, round: Round, scheduled: Scheduled) {
  const policy = toolRoundPolicy(
    scheduled.concluded, state.signal.aborted, Boolean(round.usageRequired), Boolean(round.usageUnavailable),
  )
  switch (policy) {
    case ToolRoundPolicy.None: return false
    case ToolRoundPolicy.Concluded:
      state.reason = { kind: 'concluded-by-tool', toolName: scheduled.concludedBy ?? 'unknown' }
      return true
    case ToolRoundPolicy.Aborted: state.reason = { kind: 'aborted' }; return true
    case ToolRoundPolicy.UsageRequired: state.reason = state.usageStop; return true
    case ToolRoundPolicy.UsageUnavailable:
      state.reason = accountingUsageStop(state.options.accounting) ?? { kind: 'usage-unavailable',
        modelCallId: round.report?.modelCallId ?? 'unknown' }
      return true
    default: throw new Error(`Unexpected tool round policy: ${policy}`)
  }
}

async function finishDispatch(state: TurnState, details: {
  round: Round; prepared: Prepared; scheduled: Scheduled; repeatedLimit: boolean
}) {
  const { round, prepared, scheduled, repeatedLimit } = details
  if (dispatchedStop(state, round, scheduled)) return false
  const { exhausted, reportReserveReached } = assessExhaustion({
    ...state, ...prepared, round, scheduled, repeatedLimit,
  })
  if (exhausted === undefined) return true
  const reserve = exhausted === 'tokens' && reportReserveReached && !prepared.tokenLimitBeforeDispatch
  const forced = (exhausted !== 'tokens' || reserve)
    && state.bounds.onExhausted !== 'stop' && state.admissionStop() === undefined
  state.reason = forced
    ? await forceAnswer(state.finalContext, exhausted, reserve)
    : { kind: 'budget-exhausted', budget: exhausted, forcedFinalAnswer: false,
      ...(reserve ? { trigger: 'report-reserve' as const } : {}) }
  return true
}

export async function dispatchWorkRound(state: TurnState, round: Round, step: number) {
  const prepared = prepareDispatch(state, round)
  const scheduled = await dispatchRoundTools(state, prepared, round, step)
  recordDispatch(state, round, prepared, scheduled)
  const afterToolBatch = state.options.hooks?.afterToolBatch
  if (afterToolBatch !== undefined && scheduled.results.length > 0) {
    const calls = scheduled.results.map((result, index) => ({
      toolName: round.calls[index]!.toolName, toolCallId: round.calls[index]!.callId, isError: result.isError,
    }))
    await runOptionalHook(({ signal }) => afterToolBatch(calls, signal), [{ signal: state.signal }],
      state.options, { signal: state.signal, name: 'afterToolBatch' })
  }
  await state.emit({ type: 'step-end', turn: state.turn, step, trace: round.trace })
  const repeatedLimit = recordProgress(state, round, prepared, scheduled)
  return finishDispatch(state, { round, prepared, scheduled, repeatedLimit })
}

export function canStartWorkRound(state: TurnState): boolean {
  return turnStepsAvailable(
    state.reason === undefined, state.workSteps(), state.finalizeUntil ?? state.maxSteps, state.signal.aborted,
  )
}

export async function runWorkSteps(state: TurnState) {
  while (canStartWorkRound(state)) {
    if (!await prepareWorkRound(state)) break
    const { round, step, decision } = await requestRound(state)
    if (decision.kind === 'retry') continue
    if (decision.kind === 'stop') { state.reason = decision.reason; break }
    if (!await dispatchWorkRound(state, round, step)) break
  }
}
