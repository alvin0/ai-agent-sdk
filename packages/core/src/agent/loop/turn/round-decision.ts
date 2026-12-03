import type { TurnOutcome } from '../types.ts'
import type { modelRound } from './model-round.ts'
import { commitModelRound } from './round-commit.ts'
import { retryErroredRound } from './request-retry.ts'
import { finalizeStructuredOutput, type FinalRoundContext } from './final-round.ts'
import { accountingUsageStop } from './usage-stop.ts'
import { warnDuplicateToolIds } from './tool-warnings.ts'
import { decideRound, RoundPolicy } from './round-policy.ts'

type Round = Awaited<ReturnType<typeof modelRound>>
type Decision = { kind: 'dispatch' } | { kind: 'retry' }
  | { kind: 'stop'; reason: TurnOutcome['reason'] | undefined }
type DecisionContext = {
  finalContext: FinalRoundContext; workSteps: () => number; limit: number
  usageStop: TurnOutcome['reason'] | undefined; dedicatedFinalOutput: boolean
}

function requestPolicy(ctx: DecisionContext, round: Round): RoundPolicy {
  return decideRound({
    finish: round.finish.kind,
    aborted: ctx.finalContext.signal.aborted,
    usageRequired: Boolean(round.usageRequired),
    hasUsageStop: ctx.usageStop !== undefined,
    hasCalls: round.calls.length !== 0,
    hasTools: ctx.finalContext.options.tools !== undefined,
    usageUnavailable: Boolean(round.usageUnavailable),
    dedicatedFinal: ctx.dedicatedFinalOutput,
  })
}

function stopReason(ctx: DecisionContext, round: Round, policy: RoundPolicy): TurnOutcome['reason'] | undefined {
  switch (policy) {
    case RoundPolicy.Aborted: return { kind: 'aborted' }
    case RoundPolicy.Error:
      if (round.finish.kind !== 'error') throw new Error('Round policy errored without a failure')
      return { kind: 'error', failure: round.finish.failure }
    case RoundPolicy.UsageRequired: return ctx.usageStop
    case RoundPolicy.MaxTokens: return { kind: 'max-tokens' }
    case RoundPolicy.UsageUnavailable: return accountingUsageStop(ctx.finalContext.options.accounting) ?? {
      kind: 'usage-unavailable', modelCallId: round.report?.modelCallId ?? 'unknown',
    }
    default: throw new Error(`Unexpected model round policy: ${policy}`)
  }
}

async function applyRoundPolicy(ctx: DecisionContext, round: Round, policy: RoundPolicy): Promise<Decision> {
  const final = ctx.finalContext
  if (policy === RoundPolicy.Finalize) {
    const admission = final.admissionStop()
    return { kind: 'stop', reason: admission ?? await finalizeStructuredOutput(final) }
  }
  if (policy === RoundPolicy.Completed || policy === RoundPolicy.Dispatch) {
    warnDuplicateToolIds(final.options, round.droppedDuplicateCalls)
    if (policy === RoundPolicy.Dispatch) return { kind: 'dispatch' }
    return { kind: 'stop', reason: { kind: 'completed' } }
  }
  return { kind: 'stop', reason: stopReason(ctx, round, policy) }
}

export async function processModelRound(ctx: DecisionContext, round: Round, step: number): Promise<Decision> {
  const final = ctx.finalContext
  const commitRound = async (): Promise<void> => {
    final.text = await commitModelRound({ options: final.options, emit: final.emit, text: final.text }, round)
  }
  // Failed retry candidates stay out of history until their request is terminal.
  if (round.finish.kind === 'error' && requestPolicy(ctx, round) === RoundPolicy.Retry) {
    const retry = await retryErroredRound({
      finalContext: final, workSteps: ctx.workSteps, limit: ctx.limit, commitRound,
    }, round, step)
    return retry === 'retry' ? { kind: 'retry' } : { kind: 'stop', reason: retry }
  }
  await commitRound()
  return applyRoundPolicy(ctx, round, requestPolicy(ctx, round))
}
