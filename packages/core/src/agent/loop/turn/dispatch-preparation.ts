import type { ModelCallReport } from '../../../observation/index.ts'
import type { ExhaustedBudget, ResolvedTurnBounds } from '../types.ts'
import type { RunTurnOptions } from './types.ts'
import type { modelRound } from './model-round.ts'
import type { ToolProgress } from './tool-progress.ts'
import type { ToolCallRequest } from '../../tool/pipeline.ts'
import { repeatKey, planRepeatAdmission, repeatedSuffixCycle } from './repetition.ts'
import { dispatchDeclineReason } from './dispatch-guards.ts'
import { createRepeatRecovery } from './repeat-recovery.ts'
import { turnBudgetTokens } from './report-budget.ts'

type DispatchPreparation = {
  options: RunTurnOptions; bounds: ResolvedTurnBounds; toolCalls: number
  lastRepeat: ToolProgress['lastRepeat']; successfulCalls: ToolProgress['successfulCalls']; actionSteps: string[]
  modelCallReports: ModelCallReport[]; maxTotalTokens: number; finalizeUntil: number | undefined
  finalizeReason: ExhaustedBudget | undefined; timeSpent: () => number; maxTurnDurationMs: number
}

function allowsRecovery(repeated: boolean, cycle: boolean, tokens: boolean, usageRequired?: boolean): boolean {
  return repeated && !cycle && !tokens && !usageRequired
}

function repeatedCallIds(
  calls: readonly ToolCallRequest[], { flags, counts }: ReturnType<typeof planRepeatAdmission>, limit: number,
): Set<string> {
  const repeated = flags === undefined
    ? calls.filter((_call, index) => (counts?.[index] ?? 0) >= limit)
    : calls.filter((_call, index) => flags[index + 1] === 1)
  return new Set(repeated.map(call => String(call.callId)))
}

export function prepareDispatch(ctx: DispatchPreparation, round: Awaited<ReturnType<typeof modelRound>>) {
    const remaining = Math.max(0, ctx.bounds.maxToolCalls - ctx.toolCalls)
    // Distinct intervening work may change the result. The separate step-cycle
    // guard below handles alternating patterns.
    const keys = round.calls.map(repeatKey)
    const repeatAdmission = planRepeatAdmission(keys, ctx.lastRepeat, ctx.bounds.repeatToolLimit)
    const repeatedLimitBeforeDispatch = repeatAdmission.any
    const actionPattern = keys.join('|')
    const projectedCycle = repeatedSuffixCycle(
      [...ctx.actionSteps, actionPattern],
      ctx.bounds.maxToolCycleLength,
    )
    const cycleLimitBeforeDispatch = projectedCycle !== undefined
      && projectedCycle.repetitions >= ctx.bounds.toolCycleLimit
    const budgetTokens = turnBudgetTokens(ctx.modelCallReports)
    const tokenLimitBeforeDispatch = budgetTokens !== undefined
      && budgetTokens >= ctx.maxTotalTokens
    // A model round that ran past the time budget does not start new work.
    const timeLimitBeforeDispatch = ctx.finalizeUntil === undefined && ctx.timeSpent() >= ctx.maxTurnDurationMs
    const guardDeclined = cycleLimitBeforeDispatch || tokenLimitBeforeDispatch || round.usageRequired
      || ctx.finalizeUntil !== undefined || timeLimitBeforeDispatch
    // Name the limit that actually declined the call. Reporting a repeat guard
    // as an empty budget teaches the model the wrong lesson, and it repeats the
    // call on the next turn with the budget it was told it lacked.
    const declineReason = dispatchDeclineReason({
      finalizeReason: ctx.finalizeReason, tokenLimitBeforeDispatch, timeLimitBeforeDispatch, cycleLimitBeforeDispatch,
      usageRequired: round.usageRequired,
    })
    // `continue` takes the wall down: the budget becomes a notice and the turn
    // is bounded by steps, tokens, and the run-level ledger instead. Guards
    // that mean "this is not working" still decline, whatever the setting.
    const budgetIsAWall = ctx.bounds.onExhausted !== 'continue'
    const recoveredCallIds = new Set<string>()
    // A round-wide guard must not make an unrelated old success reusable.
    // Recovery is only legal for a call that individually reached the limit and
    // whose successful result is the immediately preceding call in this streak.
    const individuallyRepeatedCallIds = repeatedCallIds(round.calls, repeatAdmission, ctx.bounds.repeatToolLimit)
    // Only ordinary dispatches request quota: repeated calls are either recovered
    // for free or individually declined. Fresh siblings keep normal admission.
    const budgetedCalls = round.calls.filter(call =>
      !individuallyRepeatedCallIds.has(String(call.callId))
      && ctx.options.tools?.get(call.toolName)?.budgetExempt !== true).length
    const recover = allowsRecovery(
      repeatedLimitBeforeDispatch, cycleLimitBeforeDispatch, tokenLimitBeforeDispatch, round.usageRequired,
    )
      ? createRepeatRecovery({ successfulCalls: ctx.successfulCalls, lastRepeat: ctx.lastRepeat,
        individuallyRepeatedCallIds, recoveredCallIds,
        tools: ctx.options.tools })
      : undefined
  return { keys, remaining, repeatedLimitBeforeDispatch, actionPattern, projectedCycle, cycleLimitBeforeDispatch,
    budgetTokens, tokenLimitBeforeDispatch, guardDeclined, declineReason, budgetIsAWall, recoveredCallIds,
    individuallyRepeatedCallIds, budgetedCalls, recover }
}
