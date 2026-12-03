import { getWireRuntime } from './internal/rust-runtime.ts'
import type { ResponsesReasoningState } from './serialize-types.ts'

export const ReplaySource = { Omit: 0, Stored: 1, Block: 2 } as const

export function replayContentSource(state: ResponsesReasoningState): number {
  const runtime = getWireRuntime()
  if (runtime === undefined) return compatibilityContentSource(state)
  const flags = (state.id === undefined ? 0 : 1) | (state.encryptedContent === undefined ? 0 : 2)
    | (state.summary === undefined ? 0 : 4) | (state.content === undefined ? 0 : 8)
  return runtime.responsesReplayContent(flags)
}

export function replaySummarySource(state: ResponsesReasoningState, hasReplayContent: boolean): number {
  const hasSummary = state.summary !== undefined && state.summary.length > 0
  const hasStoredContent = state.content !== undefined
  const runtime = getWireRuntime()
  if (runtime === undefined) return compatibilitySummarySource(hasSummary, hasReplayContent || hasStoredContent)
  const flags = (hasSummary ? 1 : 0) | (hasReplayContent ? 2 : 0) | (hasStoredContent ? 4 : 0)
  return runtime.responsesReplaySummary(flags)
}

function compatibilityContentSource(state: ResponsesReasoningState): number {
  if (state.id === undefined) return ReplaySource.Omit
  if (state.content !== undefined) return ReplaySource.Stored
  if (state.encryptedContent !== undefined || state.summary !== undefined) return ReplaySource.Omit
  return ReplaySource.Block
}

function compatibilitySummarySource(hasSummary: boolean, hasRaw: boolean): number {
  if (hasSummary) return ReplaySource.Stored
  return hasRaw ? ReplaySource.Omit : ReplaySource.Block
}
