import type { ModelCallReport } from '../../../observation/index.ts'
import type { UserMessage } from '../../../message/index.ts'
import type { TraceRef } from '../../trace/trace.ts'
import { authoritativeTokenUsage, summarizeModelCallUsage } from '../../accounting/ledger.ts'
import type { TurnEndDecision, TurnOutcome } from '../types.ts'
import type { RunTurnOptions } from './types.ts'
import { deliverQueuedInput } from './model-request-boundary.ts'
import { runOptionalHook } from './hooks.ts'
import { History } from '../../history/history.ts'

const snapshotHistory = History.prototype.snapshot

export function buildTurnOutcome(input: {
  reason: TurnOutcome['reason']; text: string; steps: number; toolCalls: number
  modelCallReports: ModelCallReport[]; traceId: TraceRef['traceId']
}): TurnOutcome {
  const usageReport = summarizeModelCallUsage(input.modelCallReports)
  const usage = authoritativeTokenUsage(usageReport)
  return { reason: input.reason, text: input.text, steps: input.steps, toolCalls: input.toolCalls,
    traceId: input.traceId, usageReport, ...usage === undefined ? {} : { usage } }
}

function appendContinuation(options: RunTurnOptions, decision: TurnEndDecision | void): void {
  if (decision?.kind !== 'continue') return
  // Validate the whole batch before appending anything. A host continuation is
  // context, never a new human request or a fresh accounting/budget scope.
  const messages: unknown = decision.messages
  if (!Array.isArray(messages) || messages.some(message => !isAppUserMessage(message))) {
    throw new TypeError('Turn continuation requires app-sourced user messages')
  }
  // One batch: a history limit hit by a later message must not leave earlier ones appended.
  options.history.appendBatch((messages as readonly UserMessage[]).map(message => ({
    event: { kind: 'user' as const, message },
  })))
}

function isAppUserMessage(value: unknown): boolean {
  if (typeof value !== 'object' || value === null) return false
  const message = value as Partial<UserMessage>
  return message.role === 'user' && typeof message.source === 'object' && message.source !== null
    && message.source.kind === 'app'
}

type HookContext = { outcome: TurnOutcome; canContinue: boolean; phase: 'onTurnEnd' | 'beforeCompletion' }

function runCompletionHook(options: RunTurnOptions, context: HookContext, signal: AbortSignal) {
  const { outcome, canContinue, phase } = context
  const hook = options.hooks?.[phase]
  const snapshot = options.history.snapshot
  if (hook === undefined && snapshot === snapshotHistory) return Promise.resolve(undefined)
  return runOptionalHook(hook, [{
    outcome, snapshot: Reflect.apply(snapshot, options.history, []), canContinue, signal,
  }], options, { signal, name: phase })
}

async function continueAfterHook(
  options: RunTurnOptions, signal: AbortSignal, context: HookContext,
): Promise<'continue' | 'end' | 'yield'> {
  const entriesBeforeHook = options.history.entries().length
  const hookSignal = signal.aborted ? new AbortController().signal : signal
  const decision = await runCompletionHook(options, context, hookSignal)
  if (signal.aborted) return 'end'
  if (decision?.kind === 'yield') return 'yield'
  if (!context.canContinue) return 'end'
  appendContinuation(options, decision)
  // Queued input is delivered only when no hook append already continues the turn.
  return (options.history.entries().length > entriesBeforeHook || deliverQueuedInput(options.history))
    ? 'continue' : 'end'
}

export function continueAfterTurnHook(
  options: RunTurnOptions, signal: AbortSignal, outcome: TurnOutcome, canContinue: boolean,
): Promise<'continue' | 'end' | 'yield'> {
  return continueAfterHook(options, signal, { outcome, canContinue, phase: 'onTurnEnd' })
}

export function continueBeforeCompletion(options: RunTurnOptions, signal: AbortSignal, outcome: TurnOutcome) {
  return continueAfterHook(options, signal, { outcome, canContinue: true, phase: 'beforeCompletion' })
}

export function turnOutcomeStatus(outcome: TurnOutcome): 'error' | 'aborted' | 'success' {
  if (outcome.reason.kind === 'error') return 'error'
  return outcome.reason.kind === 'aborted' ? 'aborted' : 'success'
}
