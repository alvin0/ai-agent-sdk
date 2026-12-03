import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'

export const WindowReason = { Completed: 1, BudgetExhausted: 2 } as const

export function finalizeWindowReason(kind: number, forced: boolean, workStep: number, maxSteps: number): boolean {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.finalizeWindowReason(kind, forced, workStep, maxSteps)
  return kind === WindowReason.Completed ? workStep >= maxSteps : kind === WindowReason.BudgetExhausted && forced
}

export function finalizeWindowFits(spent: number, reserve: number, maxTokens: number): boolean {
  const runtime = getRustRuntime()
  return runtime === undefined ? spent + reserve <= maxTokens : runtime.finalizeWindowFits(spent, reserve, maxTokens)
}

export const Confirmation = { Restore: 0, Ask: 1, Keep: 2 } as const

export function finalizedAnswerAction(flags: number): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.finalizedAnswerAction(flags)
  if ((flags & 3) !== 3) return Confirmation.Restore
  if ((flags & 4) === 0) return Confirmation.Ask
  return (flags & 8) !== 0 ? Confirmation.Keep : Confirmation.Restore
}

export const Terminal = {
  Skip: 0,
  Answered: 1,
  Deliver: 2,
  CheckAdmission: 3,
  UseUnansweredReason: 4,
  UseEmptyReason: 5,
  UseStepLimit: 6,
  UseUnansweredFailure: 7,
} as const

export const TerminalPhase = { Answer: 0, Recovery: 1, Delivered: 2, Unanswered: 3 } as const
type TerminalPhase = typeof TerminalPhase[keyof typeof TerminalPhase]

function recoveryAction(flags: number, workSteps: number, maxSteps: number): number {
  if ((flags & 2) === 0) return Terminal.Deliver
  if ((flags & 4) === 0) return Terminal.Skip
  if ((flags & 1) === 0 || workSteps >= maxSteps) return Terminal.Deliver
  if ((flags & 16) === 0) return Terminal.CheckAdmission
  return (flags & 8) !== 0 ? Terminal.Deliver : Terminal.Skip
}

function compatibilityAction(phase: TerminalPhase, flags: number, workSteps: number, maxSteps: number): number {
  switch (phase) {
    case TerminalPhase.Answer: return flags >= 9 && flags <= 11 ? Terminal.Answered : Terminal.Skip
    case TerminalPhase.Recovery: return recoveryAction(flags, workSteps, maxSteps)
    case TerminalPhase.Delivered:
      if ((flags & 2) !== 0) return Terminal.UseUnansweredReason
      return (flags & 1) !== 0 ? Terminal.UseEmptyReason : Terminal.Skip
    case TerminalPhase.Unanswered: return workSteps >= maxSteps ? Terminal.UseStepLimit : Terminal.UseUnansweredFailure
  }
}

export function terminalAnswerAction(phase: TerminalPhase, flags: number, workSteps = 0, maxSteps = 0): number {
  const runtime = getRustRuntime()
  return runtime === undefined
    ? compatibilityAction(phase, flags, workSteps, maxSteps)
    : runtime.terminalAnswerAction(phase, flags, workSteps, maxSteps)
}

export const FinalRoundDisposition = {
  Completed: 0, Aborted: 1, Error: 2, InvalidToolCall: 3, MaxTokens: 4, UsageRequired: 5, UsageUnavailable: 6,
} as const

export function finalRoundDisposition(flags: number): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.finalRoundDisposition(flags)
  if ((flags & 1) !== 0) return FinalRoundDisposition.Aborted
  if ((flags & 2) !== 0) {
    return (flags & 4) !== 0 ? FinalRoundDisposition.InvalidToolCall : FinalRoundDisposition.Error
  }
  if ((flags & 8) !== 0) return FinalRoundDisposition.MaxTokens
  if ((flags & 16) !== 0) return FinalRoundDisposition.UsageRequired
  if ((flags & 32) !== 0) return FinalRoundDisposition.UsageUnavailable
  return FinalRoundDisposition.Completed
}
