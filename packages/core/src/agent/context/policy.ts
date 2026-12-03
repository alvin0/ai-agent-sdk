import { getRustRuntime } from '../../internal/rust-runtime/index.ts'

export const ContextFact = {
  hasState: 0, hasLiveContent: 1, stringRevision: 2, stringText: 3, sameRevision: 4, sameText: 5, bytes: 6,
} as const

export const ContextAction = {
  keep: 0, retract: 1, invalid: 2, adoptRevision: 3, oversized: 4, write: 5,
} as const

type FactReader = (fact: number) => number

export function contextAction(read: FactReader, maxTextBytes: number): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined && typeof maxTextBytes === 'number') {
    return runtime.contextSectionDecision(read, maxTextBytes)
  }
  return compatibleContextAction(read, maxTextBytes)
}

function compatibleContextAction(read: FactReader, maxTextBytes: number): number {
  if (!read(ContextFact.hasState)) return read(ContextFact.hasLiveContent) ? ContextAction.retract : ContextAction.keep
  if (!read(ContextFact.stringRevision) || !read(ContextFact.stringText)) return ContextAction.invalid
  if (read(ContextFact.hasLiveContent)) {
    if (read(ContextFact.sameRevision)) return ContextAction.keep
    if (read(ContextFact.sameText)) return ContextAction.adoptRevision
  }
  return read(ContextFact.bytes) > maxTextBytes ? ContextAction.oversized : ContextAction.write
}

export function needsContextResync(adopted: boolean, sameGeneration: boolean): boolean {
  return getRustRuntime()?.contextSectionNeedsResync(adopted, sameGeneration) ?? (!adopted || !sameGeneration)
}
