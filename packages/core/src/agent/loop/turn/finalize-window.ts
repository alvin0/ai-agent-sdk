import type { Message } from '../../../message/index.ts'
import type { ExhaustedBudget, TurnOutcome } from '../types.ts'
import type { RunTurnOptions } from './types.ts'
import { hasQueuedInput } from './model-request-boundary.ts'
import type { ModelCallReport } from '../../../observation/index.ts'
import { budgetTokenTotal, summarizeModelCallUsage } from '../../accounting/ledger.ts'
import { costliestRequest } from './report-budget.ts'
import { finalizeWindowFits, finalizeWindowReason, WindowReason } from './finalization-policy.ts'

type FinalizableReason = Extract<TurnOutcome['reason'], { kind: 'budget-exhausted' } | { kind: 'completed' }>
type WindowContext = {
  maxTotalTokens: number; modelCallReports: readonly ModelCallReport[]
  options: RunTurnOptions; reason: TurnOutcome['reason'] | undefined; text: string
  finalizeUntil: number | undefined; finalizeSteps: number; workStep: number; maxSteps: number
  signal: AbortSignal; admissionStop: () => TurnOutcome['reason'] | undefined
}

function eligibleReason(ctx: WindowContext): FinalizableReason | undefined {
  if (ctx.reason?.kind === 'budget-exhausted') {
    return finalizeWindowReason(WindowReason.BudgetExhausted, Boolean(ctx.reason.forcedFinalAnswer), 0, 0)
      ? ctx.reason : undefined
  }
  if (ctx.reason?.kind === 'completed'
    && finalizeWindowReason(WindowReason.Completed, false, ctx.workStep, ctx.maxSteps)) return ctx.reason
  return undefined
}

function canOpenWindow(ctx: WindowContext): boolean {
  return ctx.finalizeUntil === undefined && ctx.options.finalize !== undefined && ctx.finalizeSteps > 0
    && ctx.text.trim() !== '' && !ctx.signal.aborted && ctx.admissionStop() === undefined
    && !hasQueuedInput(ctx.options.history) && finalizeFits(ctx)
}

function finalizeFits(ctx: WindowContext): boolean {
  const spent = budgetTokenTotal(summarizeModelCallUsage(ctx.modelCallReports))
  return spent === undefined || finalizeWindowFits(spent, costliestRequest(ctx.modelCallReports), ctx.maxTotalTokens)
}

export function openFinalizeWindow(ctx: WindowContext): {
  origin: FinalizableReason; budget: ExhaustedBudget; message: Message | undefined; until: number; promptSeq: number
} | undefined {
  const reason = eligibleReason(ctx)
  if (reason === undefined || !canOpenWindow(ctx)) return undefined
  const prompt = ctx.options.finalize?.prompt({ text: ctx.text, reason })
  if (prompt === undefined) return undefined
  const promptSeq = ctx.options.history.append({ kind: 'user', message: prompt }).seq
  return { origin: reason, budget: reason.kind === 'budget-exhausted' ? reason.budget : 'steps',
    message: ctx.options.history.messages().findLast(message => message.role === 'assistant'),
    until: ctx.workStep + ctx.finalizeSteps, promptSeq,
  }
}
