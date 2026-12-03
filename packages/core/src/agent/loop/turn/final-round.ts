import { createUserMessage } from '../../../message/index.ts'
import type { ModelCallReport } from '../../../observation/index.ts'
import type { TraceRef } from '../../trace/trace.ts'
import type { AgentEvent, AgentMaintenanceEvent, ExhaustedBudget, TurnOutcome } from '../types.ts'
import { emitAssistantContent, hasImageOutput, recordAssistant, textOf } from './content.ts'
import { accountingUsageStop } from './usage-stop.ts'
import type { modelRound } from './model-round.ts'
import { requestModelRound, type RequestRetryState } from './request-round.ts'
import { runOptionalHook } from './hooks.ts'
import { finalRoundDisposition, FinalRoundDisposition } from './finalization-policy.ts'
import { turnStepsAvailable } from './turn-limits.ts'
import type { RunTurnOptions } from './types.ts'

export const MAX_FREE_REQUEST_RETRIES = 8

type FinalRound = Awaited<ReturnType<typeof modelRound>>

export type FinalRoundContext = RequestRetryState & {
  options: RunTurnOptions
  signal: AbortSignal
  emit: (event: AgentEvent) => Promise<void>
  emitMaintenance: (event: AgentMaintenanceEvent) => Promise<void>
  root: TraceRef
  turn: number
  steps: number
  retriedRounds: number
  text: string
  modelCallReports: ModelCallReport[]
  position: () => { workStep: number; finalizing: boolean }
  admissionStop: (pendingReport?: ModelCallReport) => TurnOutcome['reason'] | undefined
}

function hasRetryBudget(retries: number): boolean {
  return typeof retries === 'number'
    ? turnStepsAvailable(true, retries, MAX_FREE_REQUEST_RETRIES, false)
    : retries < MAX_FREE_REQUEST_RETRIES
}

function shouldRetryFinal(ctx: FinalRoundContext, final: FinalRound): boolean {
  return final.finish.kind === 'error' && !final.usageRequired && !ctx.signal.aborted
    && !final.usageUnavailable && hasRetryBudget(ctx.retriedRounds)
    && ctx.admissionStop(final.report) === undefined
}

export async function retryFinalRound(
  ctx: FinalRoundContext, first: FinalRound, phase: 'final' | 'forced-final',
): Promise<FinalRound> {
  let final = first
  while (shouldRetryFinal(ctx, final)) {
    if (final.finish.kind !== 'error') break
    const decision = await runOptionalHook(ctx.options.hooks?.onRequestError, [{
      turn: ctx.turn, step: ctx.steps + 1, failure: final.finish.failure,
      consecutiveFailures: ctx.consecutiveFailures, retries: ctx.grantedRetries,
      snapshot: ctx.options.history.snapshot(), signal: ctx.signal,
      ...(ctx.options.logger === undefined ? {} : { logger: ctx.options.logger }),
      emit: ctx.emitMaintenance,
    }], ctx.options, { signal: ctx.signal, name: 'onRequestError' })
      .catch((error: unknown) => {
        if (ctx.signal.aborted) return 'fail' as const
        throw error
      })
    if (decision !== 'retry' || ctx.admissionStop(final.report) !== undefined) break
    ctx.grantedRetries++
    if (final.report !== undefined) ctx.modelCallReports.push(final.report)
    ctx.steps++
    ctx.retriedRounds++
    final = await requestModelRound(ctx, {
      options: ctx.options, signal: ctx.signal, emit: ctx.emit,
      emitMaintenance: ctx.emitMaintenance, root: ctx.root, turn: ctx.turn,
      step: ctx.steps + 1, phase, position: ctx.position(),
    })
  }
  return final
}

/** A round that stopped with nothing for the user: no text and no image it produced. */
function emptyStop(round: FinalRound): boolean {
  const content = round.message?.content ?? []
  return round.finish.kind === 'stop' && textOf(content).trim() === '' && !hasImageOutput(content)
}

async function retryEmptyFinalAnswer(ctx: FinalRoundContext, final: FinalRound): Promise<FinalRound> {
  if (final.report !== undefined) ctx.modelCallReports.push(final.report)
  if (final.message !== undefined) {
    recordAssistant(ctx.options.history, { kind: 'assistant', message: final.message,
      ...final.usage === undefined ? {} : { usage: final.usage } })
  }
  ctx.options.history.append({ kind: 'user', message: createUserMessage({
    source: { kind: 'app', producer: 'forced-answer-empty' },
    content: [{ type: 'text',
      text: 'Your last reply contained no answer. Tools are disabled now. Write the answer for the user now, in text, '
        + 'from the evidence already gathered, and state what could not be checked.' }],
  }) })
  ctx.steps++
  ctx.retriedRounds++
  return requestModelRound(ctx, {
    options: ctx.options, signal: ctx.signal, emit: ctx.emit,
    emitMaintenance: ctx.emitMaintenance, root: ctx.root, turn: ctx.turn,
    step: ctx.steps + 1, phase: 'forced-final', position: ctx.position(),
  })
}

function observeFinalFacts(ctx: FinalRoundContext, final: FinalRound, forced: boolean): number {
  // The host observes each property only when the earlier gates allow it.
  if (ctx.signal.aborted || final.finish.kind === 'aborted') return 1
  if (final.finish.kind === 'error') {
    return 2 | (forced && final.finish.failure.code === 'INVALID_TOOL_CALL' ? 4 : 0)
  }
  if (final.finish.kind === 'max-tokens') return 8
  if (final.usageRequired) return 16
  return final.usageUnavailable ? 32 : 0
}

type ForcedBudget = { readonly exhausted: ExhaustedBudget; readonly reserveTrigger: boolean }

function finalReason(
  ctx: FinalRoundContext, final: FinalRound, forced?: ForcedBudget,
): TurnOutcome['reason'] {
  const disposition = finalRoundDisposition(observeFinalFacts(ctx, final, forced !== undefined))
  switch (disposition) {
    case FinalRoundDisposition.Aborted: return { kind: 'aborted' }
    case FinalRoundDisposition.Error:
      return { kind: 'error', failure: (final.finish as Extract<FinalRound['finish'], { kind: 'error' }>).failure }
    case FinalRoundDisposition.InvalidToolCall:
      ctx.text = ''
      return exhaustedReason(forced!.exhausted, forced!.reserveTrigger, false)
    case FinalRoundDisposition.MaxTokens: return { kind: 'max-tokens' }
    case FinalRoundDisposition.UsageRequired:
      return { kind: 'error', failure: {
        message: 'provider usage is required by the configured run policy', code: 'USAGE_REQUIRED',
      } }
    case FinalRoundDisposition.UsageUnavailable: return finalUsageUnavailable(ctx, final)
    default: return completedFinalReason(ctx, final, forced)
  }
}

function finalUsageUnavailable(ctx: FinalRoundContext, final: FinalRound): TurnOutcome['reason'] {
  return accountingUsageStop(ctx.options.accounting) ?? {
    kind: 'usage-unavailable', modelCallId: final.report?.modelCallId ?? 'unknown',
  }
}

function completedFinalReason(
  ctx: FinalRoundContext, final: FinalRound, forced: ForcedBudget | undefined,
): TurnOutcome['reason'] {
  if (forced === undefined) return { kind: 'completed' }
  // An image the model produced also counts as a forced answer.
  return exhaustedReason(forced.exhausted, forced.reserveTrigger,
    ctx.text.trim() !== '' || hasImageOutput(final.message?.content ?? []))
}

function exhaustedReason(
  exhausted: ExhaustedBudget, reserveTrigger: boolean, forcedFinalAnswer: boolean,
): TurnOutcome['reason'] {
  return { kind: 'budget-exhausted', budget: exhausted, forcedFinalAnswer,
    ...(reserveTrigger ? { trigger: 'report-reserve' as const } : {}) }
}

async function finishForcedAnswer(
  ctx: FinalRoundContext, final: FinalRound, exhausted: ExhaustedBudget, reserveTrigger: boolean,
): Promise<TurnOutcome['reason']> {
  ctx.steps++
  if (final.report !== undefined) ctx.modelCallReports.push(final.report)
  if (final.message !== undefined) {
    recordAssistant(ctx.options.history, { kind: 'assistant', message: final.message,
      ...final.usage === undefined ? {} : { usage: final.usage } })
    await ctx.emit({ type: 'assistant-message', message: final.message, trace: final.trace })
    await emitAssistantContent(final, ctx.emit)
    ctx.text = textOf(final.message.content)
  } else ctx.text = ''
  return finalReason(ctx, final, { exhausted, reserveTrigger })
}

export async function forceAnswer(
  ctx: FinalRoundContext, exhausted: ExhaustedBudget, reserveTrigger: boolean,
): Promise<TurnOutcome['reason']> {
  let final = await retryFinalRound(ctx, await requestModelRound(ctx, {
    options: ctx.options, signal: ctx.signal, emit: ctx.emit,
    emitMaintenance: ctx.emitMaintenance, root: ctx.root, turn: ctx.turn,
    step: ctx.steps + 1, phase: 'forced-final', position: ctx.position(),
  }), 'forced-final')
  const unanswered = (round: FinalRound): boolean => !round.usageRequired && !round.usageUnavailable
    && (emptyStop(round) || (round.finish.kind === 'error' && round.finish.failure.code === 'INVALID_TOOL_CALL'))
  if (unanswered(final) && !ctx.signal.aborted && hasRetryBudget(ctx.retriedRounds)
    && ctx.admissionStop(final.report) === undefined) final = await retryEmptyFinalAnswer(ctx, final)
  return finishForcedAnswer(ctx, final, exhausted, reserveTrigger)
}

export async function finalizeStructuredOutput(ctx: FinalRoundContext): Promise<TurnOutcome['reason']> {
  ctx.options.history.append({ kind: 'user', message: createUserMessage({
    source: { kind: 'app', producer: 'structured-output-finalizer' },
    content: [{ type: 'text',
      text: 'The process phase is complete. Return the final answer now in the requested output format. '
        + 'Do not call tools.',
    }],
  }) })
  const final = await retryFinalRound(ctx, await requestModelRound(ctx, {
    options: ctx.options, signal: ctx.signal, emit: ctx.emit, emitMaintenance: ctx.emitMaintenance,
    root: ctx.root, turn: ctx.turn, step: ctx.steps + 1, phase: 'final', position: ctx.position(),
  }), 'final')
  ctx.steps++
  if (final.report !== undefined) ctx.modelCallReports.push(final.report)
  if (final.message !== undefined) {
    recordAssistant(ctx.options.history, { kind: 'assistant', message: final.message,
      ...final.usage === undefined ? {} : { usage: final.usage } })
    await ctx.emit({ type: 'assistant-message', message: final.message, trace: final.trace })
    await emitAssistantContent(final, ctx.emit)
    ctx.text = textOf(final.message.content)
  }
  return finalReason(ctx, final)
}
