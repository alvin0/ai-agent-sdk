import type { ResolvedTurnBounds, TurnOutcome, ExhaustedBudget } from '../types.ts'
import type { modelRound } from './model-round.ts'
import type { scheduleToolCalls } from '../schedule.ts'
import { repeatKey } from './repetition.ts'
import type { ModelCallReport } from '../../../observation/index.ts'
import { reportReserve } from './report-budget.ts'
import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'

type ExhaustionContext = {
  modelCallReports: readonly ModelCallReport[]
  bounds: ResolvedTurnBounds; budgetTokens: number | undefined; maxTotalTokens: number; maxSteps: number
  repeatedLimitBeforeDispatch: boolean; round: Awaited<ReturnType<typeof modelRound>>
  recoveredCallIds: Set<string>; recoveredReplanKeys: Set<string>; individuallyRepeatedCallIds: Set<string>
  scheduled: Awaited<ReturnType<typeof scheduleToolCalls>>; signal: AbortSignal
  cycleLimitBeforeDispatch: boolean; tokenLimitBeforeDispatch: boolean; budgetIsAWall: boolean
  budgetedCalls: number; remaining: number; consecutiveErrors: number; repeatedLimit: boolean
  finalizeUntil: number | undefined; maxTurnDurationMs: number
  workSteps: () => number; timeSpent: () => number; admissionStop: () => TurnOutcome['reason'] | undefined
}

function replanBudgetAllows(ctx: ExhaustionContext, reserveReached: boolean): boolean {
  return !ctx.cycleLimitBeforeDispatch && !ctx.tokenLimitBeforeDispatch && !reserveReached
}

function replanRunAllows(ctx: ExhaustionContext): boolean {
  return !ctx.round.usageRequired && !ctx.round.usageUnavailable && !ctx.signal.aborted
    && !(ctx.budgetIsAWall && ctx.budgetedCalls > ctx.remaining)
    && ctx.consecutiveErrors === 0 && ctx.workSteps() < ctx.maxSteps
    && ctx.bounds.onExhausted !== 'stop' && ctx.admissionStop() === undefined
}

function canReplanRecovered(ctx: ExhaustionContext, reportReserveReached: boolean): boolean {
  return ctx.repeatedLimitBeforeDispatch
      && ctx.recoveredCallIds.size === ctx.round.calls.length
      && ctx.round.calls.every(call => ctx.recoveredCallIds.has(String(call.callId))
        && !ctx.recoveredReplanKeys.has(repeatKey(call)))
      && ctx.scheduled.results.length === ctx.round.calls.length
      && ctx.scheduled.results.every(result => !result.isError)
      && ctx.scheduled.dispatched === 0 && ctx.scheduled.declined === 0
      && replanBudgetAllows(ctx, reportReserveReached)
      && replanRunAllows(ctx)
}

function hasFreshDispatch(ctx: ExhaustionContext): boolean {
  return ctx.repeatedLimitBeforeDispatch
      && [...ctx.individuallyRepeatedCallIds].every(id => ctx.recoveredCallIds.has(id))
      && ctx.scheduled.results.length === ctx.round.calls.length
      && ctx.scheduled.dispatched > 0 && ctx.scheduled.declined === 0

}

function exhaustedBudget(
  ctx: ExhaustionContext, reportReserveReached: boolean, recoveredWithFreshDispatch: boolean,
): ExhaustedBudget | undefined {
  if (ctx.tokenLimitBeforeDispatch || reportReserveReached) return 'tokens'
  if (ctx.cycleLimitBeforeDispatch) return 'tool-call-cycle'
  if (ctx.budgetIsAWall && ctx.budgetedCalls > ctx.remaining) return 'tool-calls'
  if (ctx.consecutiveErrors >= ctx.bounds.maxConsecutiveToolErrors) return 'consecutive-tool-errors'
  if (ctx.repeatedLimit && !recoveredWithFreshDispatch) return 'repeated-tool-call'
  return ctx.workSteps() >= ctx.maxSteps ? 'steps' : undefined
}

const exhaustionReasons = [
  undefined, 'tokens', 'tool-call-cycle', 'tool-calls', 'consecutive-tool-errors', 'repeated-tool-call', 'steps',
] as const satisfies readonly (ExhaustedBudget | undefined)[]

function exhaustionFacts(
  ctx: ExhaustionContext, reserveReached: boolean, hasFreshDispatch: boolean, recoveredOnly: boolean,
): number {
  return Number(ctx.tokenLimitBeforeDispatch) | Number(reserveReached) << 1
    | Number(ctx.cycleLimitBeforeDispatch) << 2 | Number(ctx.budgetIsAWall && ctx.budgetedCalls > ctx.remaining) << 3
    | Number(ctx.consecutiveErrors >= ctx.bounds.maxConsecutiveToolErrors) << 4
    | Number(ctx.repeatedLimit && !hasFreshDispatch) << 5 | Number(ctx.workSteps() >= ctx.maxSteps) << 6
    | Number(ctx.finalizeUntil !== undefined) << 7 | Number(recoveredOnly) << 8
}

function decideExhaustion(
  ctx: ExhaustionContext, reserveReached: boolean, hasFreshDispatch: boolean, recoveredOnly: boolean,
): ExhaustedBudget | undefined {
  const runtime = getRustRuntime()
  if (runtime !== undefined) {
    const action = runtime.turnExhaustion(exhaustionFacts(ctx, reserveReached, hasFreshDispatch, recoveredOnly))
    if (action !== 0 && exhaustionReasons[action] === undefined) {
      throw new Error(`Unexpected exhaustion action: ${action}`)
    }
    return exhaustionReasons[action]
  }
  // A finalize window can end early at the hard token limit.
  if (ctx.finalizeUntil !== undefined) return ctx.tokenLimitBeforeDispatch ? 'tokens' : undefined
  return recoveredOnly ? undefined : exhaustedBudget(ctx, reserveReached, hasFreshDispatch)
}

function reachedReportReserve(ctx: ExhaustionContext): boolean {
  return ctx.bounds.maxTotalTokens !== 'auto' && ctx.bounds.finalReportReserveTokens > 0
    && ctx.budgetTokens !== undefined
    && ctx.budgetTokens >= ctx.maxTotalTokens
      - reportReserve(ctx.bounds.finalReportReserveTokens, ctx.maxTotalTokens, ctx.modelCallReports)
}

function markRecoveredFreshCalls(
  ctx: ExhaustionContext, exhausted: ExhaustedBudget | undefined, recoveredWithFreshDispatch: boolean,
): void {
    if (exhausted === undefined && recoveredWithFreshDispatch) {
      for (const call of ctx.round.calls) {
        if (ctx.recoveredCallIds.has(String(call.callId))) ctx.recoveredReplanKeys.add(repeatKey(call))
      }
    }

}

export function assessExhaustion(ctx: ExhaustionContext): {
  exhausted: ExhaustedBudget | undefined; reportReserveReached: boolean
} {
    const reportReserveReached = reachedReportReserve(ctx)
    const recoveredOnlyReplan = canReplanRecovered(ctx, reportReserveReached)
    // A repeated call cannot poison new work in the same model batch. Successful
    // recovery alongside a real dispatch is ordinary progress, not an extra pure
    // duplicate replan. The other exhaustion checks below still apply.
    const recoveredWithFreshDispatch = hasFreshDispatch(ctx)
    if (recoveredOnlyReplan) {
      for (const call of ctx.round.calls) ctx.recoveredReplanKeys.add(repeatKey(call))
  }
  let exhausted = decideExhaustion(ctx, reportReserveReached, recoveredWithFreshDispatch, recoveredOnlyReplan)
    markRecoveredFreshCalls(ctx, exhausted, recoveredWithFreshDispatch)
    // Time is checked at every step boundary, not only after tool work.
    if (exhausted === undefined && ctx.finalizeUntil === undefined
      && ctx.timeSpent() >= ctx.maxTurnDurationMs) exhausted = 'time'
    return { exhausted, reportReserveReached }
}
