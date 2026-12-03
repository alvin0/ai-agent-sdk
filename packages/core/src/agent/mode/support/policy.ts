import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'

export const ModeFact = Object.freeze({
  yieldOverride: 0, continueWithContext: 1, completed: 2, canContinue: 3, hasCompletion: 4,
  hasDraft: 5, alreadyNudged: 6, markerReply: 7, markerText: 8, userAborted: 9, incrementAnswers: 10,
  hasText: 11, yielded: 12, concluded: 13, budgetExhausted: 14, forcedFinal: 15, hasImage: 16,
  exactlyOneSubmission: 17, validSiblings: 18, dispatched: 19, isSubmission: 20, completionExempt: 21,
  submissionError: 22, accepted: 23,
} as const)

export const DeepModeDecision = Object.freeze({
  ignore: 0, honorHook: 1, nudgeOrphan: 2, promptWithDraft: 3, promptWithoutDraft: 4,
} as const)

export const ProgressDecision = Object.freeze({ ignore: 0, apply: 1, invalidateCompletion: 2 } as const)

type ModeReader = (fact: number) => number
type FactMap<Input> = Readonly<Record<number, (input: Input) => unknown>>

export function observeModeFact<Input>(facts: FactMap<Input>, input: Input, fact: number): number {
  const read = facts[fact]
  if (read === undefined) throw new RangeError(`unknown agent mode fact ${fact}`)
  const observed = read(input)
  if (typeof observed === 'number') return observed
  return observed ? 1 : 0
}

function check(read: ModeReader, fact: number): boolean {
  return !!read(fact)
}

function needsOrphanPrompt(read: ModeReader): boolean {
  return check(read, ModeFact.completed) && check(read, ModeFact.canContinue)
    && check(read, ModeFact.hasCompletion) && !check(read, ModeFact.hasDraft)
    && !check(read, ModeFact.alreadyNudged) && check(read, ModeFact.markerReply) && check(read, ModeFact.markerText)
}

function needsSelfCheck(read: ModeReader): boolean {
  return check(read, ModeFact.completed) && check(read, ModeFact.canContinue)
    && !check(read, ModeFact.hasCompletion) && !check(read, ModeFact.userAborted)
}

function compatibleDeepDecision(read: ModeReader, limit: number): number {
  if (check(read, ModeFact.yieldOverride) || check(read, ModeFact.continueWithContext)) {
    return DeepModeDecision.honorHook
  }
  if (needsOrphanPrompt(read)) return DeepModeDecision.nudgeOrphan
  if (!needsSelfCheck(read) || read(ModeFact.incrementAnswers) >= limit) return DeepModeDecision.ignore
  return check(read, ModeFact.hasText) && !check(read, ModeFact.markerText)
    ? DeepModeDecision.promptWithDraft : DeepModeDecision.promptWithoutDraft
}

export function deepModeDecision(read: ModeReader, limit: number): number {
  return getRustRuntime()?.deepModeDecision(read, limit) ?? compatibleDeepDecision(read, limit)
}

function basicCompletion(read: ModeReader): boolean {
  return check(read, ModeFact.concluded)
    || (check(read, ModeFact.completed) && (check(read, ModeFact.hasText) || check(read, ModeFact.hasImage)))
}

function deepCompletion(read: ModeReader): boolean {
  return check(read, ModeFact.hasCompletion) && !check(read, ModeFact.userAborted)
    && (check(read, ModeFact.completed) || check(read, ModeFact.concluded)
      || (check(read, ModeFact.budgetExhausted) && check(read, ModeFact.forcedFinal)))
    && check(read, ModeFact.hasText)
}

function compatibleCompletion(basic: boolean, read: ModeReader): boolean {
  if (check(read, ModeFact.yielded)) return false
  return basic ? basicCompletion(read) : deepCompletion(read)
}

export function agentModeCompletionGate(basic: boolean, read: ModeReader): boolean {
  return getRustRuntime()?.agentModeCompletionGate(basic, read) ?? compatibleCompletion(basic, read)
}

function agentModeSubmissionGate(read: ModeReader): boolean {
  return getRustRuntime()?.agentModeSubmissionGate(read)
    ?? (check(read, ModeFact.exactlyOneSubmission) && check(read, ModeFact.validSiblings))
}

const submissionFacts = {
  [ModeFact.exactlyOneSubmission]: (reads: readonly [() => boolean, () => boolean]) => reads[0](),
  [ModeFact.validSiblings]: (reads: readonly [() => boolean, () => boolean]) => reads[1](),
}

export function validCompletionSubmission(exactlyOne: () => boolean, validSiblings: () => boolean): boolean {
  const reads = [exactlyOne, validSiblings] as const
  return agentModeSubmissionGate(fact => observeModeFact(submissionFacts, reads, fact))
}

function compatibleCandidate(read: ModeReader): number {
  return check(read, ModeFact.isSubmission) && !check(read, ModeFact.submissionError) && check(read, ModeFact.accepted)
    ? ProgressDecision.apply : ProgressDecision.ignore
}

function compatibleProgress(candidate: boolean, read: ModeReader): number {
  if (candidate) return compatibleCandidate(read)
  if (!check(read, ModeFact.dispatched) || check(read, ModeFact.isSubmission)
    || check(read, ModeFact.completionExempt)) return ProgressDecision.ignore
  return check(read, ModeFact.hasCompletion) ? ProgressDecision.invalidateCompletion : ProgressDecision.apply
}

export function agentModeProgressGate(candidate: boolean, read: ModeReader): number {
  return getRustRuntime()?.agentModeProgressGate(candidate, read) ?? compatibleProgress(candidate, read)
}
