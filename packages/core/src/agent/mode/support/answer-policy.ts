import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'

export const AnswerFact = Object.freeze({
  hasOnlyText: 0, exact: 1, cut: 2, prefix: 3, stopCandidate: 4, embedded: 5, turnEnd: 6, candidate: 7,
  hasHeld: 8, toolCall: 9, terminalChanged: 10, hasDraft: 11, keptRestored: 12, deep: 13, hasToolCalls: 14, hasText: 15,
} as const)

export const AnswerPhase = Object.freeze({
  message: 0, held: 1, terminalCut: 2, terminalRestore: 3, ordinary: 4,
} as const)

export const AnswerDirective = Object.freeze({
  pass: 0, hold: 1, flush: 2, drop: 3, keepBare: 4, keepEmbedded: 5, markCut: 6, restore: 7, sanitize: 8, draft: 9,
} as const)

type Phase = typeof AnswerPhase[keyof typeof AnswerPhase]
type ReadAnswer = (fact: number) => number

export function holdsAnswerText(prefix: boolean, leading: boolean): boolean {
  return getRustRuntime()?.agentAnswerHold(prefix, leading) ?? (prefix || leading)
}

function messageDirective(read: ReadAnswer): number {
  const bare = read(AnswerFact.hasOnlyText)
    && (read(AnswerFact.exact) || (read(AnswerFact.cut) && read(AnswerFact.prefix)))
  read(AnswerFact.stopCandidate)
  if (bare) return AnswerDirective.keepBare
  return read(AnswerFact.embedded) ? AnswerDirective.keepEmbedded : AnswerDirective.flush
}

function heldDirective(read: ReadAnswer): number {
  if (read(AnswerFact.turnEnd) && read(AnswerFact.candidate) && read(AnswerFact.prefix)) return AnswerDirective.drop
  return read(AnswerFact.turnEnd) || read(AnswerFact.toolCall) ? AnswerDirective.flush : AnswerDirective.hold
}

function ordinaryDirective(read: ReadAnswer): number {
  if (read(AnswerFact.embedded)) return AnswerDirective.sanitize
  return read(AnswerFact.deep) && !read(AnswerFact.hasToolCalls) && read(AnswerFact.hasText)
    ? AnswerDirective.draft : AnswerDirective.pass
}

const compatible = {
  [AnswerPhase.message]: messageDirective,
  [AnswerPhase.held]: heldDirective,
  [AnswerPhase.terminalCut]: (read: ReadAnswer) => read(AnswerFact.candidate)
    && read(AnswerFact.hasHeld) && read(AnswerFact.prefix) ? AnswerDirective.markCut : AnswerDirective.pass,
  [AnswerPhase.terminalRestore]: (read: ReadAnswer) => read(AnswerFact.terminalChanged)
    && read(AnswerFact.hasDraft) && !read(AnswerFact.keptRestored) ? AnswerDirective.restore : AnswerDirective.pass,
  [AnswerPhase.ordinary]: ordinaryDirective,
}

export function answerDirective(phase: Phase, read: ReadAnswer): number {
  return getRustRuntime()?.agentAnswerDirective(phase, read) ?? compatible[phase](read)
}
