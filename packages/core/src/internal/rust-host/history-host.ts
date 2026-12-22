import { historyImageEffects } from './history-images.ts'
import { initialHistory } from './initial-history.ts'
import { captureLimit, hostError } from './session-bindings.ts'
import { bindHandleMethods } from './bind-handle-methods.ts'
import { agentPolicy, requireAgentRuntime } from './agent-policy.ts'
import { deepFreeze } from '../../primitives/index.ts'
import { projectStoredHistory, projectStoredMessages } from '../../agent/history/project.ts'
import type { HistoryEvent, HistoryLimits, HistorySnapshot, ResolvedHistoryLimits } from '../../agent/history/types.ts'
import { resolveHistoryLimits, serializedBytes } from '../../agent/history/config.ts'
import { countImages, resolveImageRetention, type ImageRetentionOptions } from '../../agent/history/image-retention.ts'
import { preRetentionLimits, pruneEvents, pruneSnapshotImages } from '../../agent/history/image-retention-storage.ts'
import { snapshotEntries, assertEntriesWithinLimits, emptyValidationState, cloneValidationState,
  admitHistoryEntry, validateEntries } from '../../agent/history/validation.ts'
import { cloneHistoryValue, excludeHostClone, freezeDetachedHistory, historyJournalHooks, invalidateJournalRange,
  usesNativeHistoryClone, trackHistoryJournal } from '../../agent/history/journal-indexes.ts'
import { cloneAndMeasureHistoryCandidate, historyTextReader, measureHistoryCandidate, onlyAppends } from './history-batch.ts'
import type { History } from '../../agent/history/history.ts'

const hooks = () => ({ bindHandleMethods, agentPolicy, deepFreeze, projectStoredHistory, projectStoredMessages, resolveHistoryLimits,
  historyImageEffects, countImages, resolveImageRetention, preRetentionLimits, pruneEvents, pruneSnapshotImages,
  snapshotEntries, assertEntriesWithinLimits, emptyValidationState, cloneValidationState, admitHistoryEntry,
  serializedBytes, validateEntries, cloneHistoryValue, excludeHostClone, freezeDetachedHistory,
  invalidateJournalRange, usesNativeHistoryClone, historyJournalHooks, trackHistoryJournal, readHistoryEvents,
  historyTextReader, measureHistoryCandidate, cloneAndMeasureHistoryCandidate, onlyAppends })

function readHistoryEvents(writes: readonly { event: HistoryEvent }[]): HistoryEvent[] {
  return writes.map(write => write.event)
}

type HistoryHost = Pick<History, 'append' | 'appendBatch' | 'entries' | 'messages' | 'surface' | 'generation'
  | 'snapshot' | 'configureImageRetention' | 'imageRetentionPolicy' | 'imageRetentionSnapshot' | 'recordImageRetention'>
export type { HistoryHost }

const historyLimits = new WeakMap<History, ResolvedHistoryLimits>()

export function retainedHistoryLimits(owner: History): ResolvedHistoryLimits | undefined {
  return historyLimits.get(owner)
}

export function createHistoryHost(owner: History, limits: HistoryLimits): HistoryHost {
  const runtime = requireAgentRuntime()
  return runtime.coreJsGlue('historyHost', ['admit', { runtime, owner, limits, captureLimit, hostError, historyLimits,
    initialHistory, create(resolved: ResolvedHistoryLimits, transfer: object) {
      const lifecycle = { ...hooks(), transfer, resolveHistoryLimits: () => resolved }
      return runtime.coreJsGlue('historyHost', ['create', lifecycle, owner, resolved])
    },
  }]) as HistoryHost
}
export function restoreHistoryHost(snapshot: HistorySnapshot, limits: HistoryLimits, retention: ImageRetentionOptions | undefined,
  create: (limits: HistoryLimits) => HistoryHost): History {
  return requireAgentRuntime().coreJsGlue('historyHost', ['restore', hooks(), snapshot, limits, retention, create]) as History
}
