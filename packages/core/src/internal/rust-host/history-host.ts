import { historyImageEffects } from './history-images.ts'
import { captureFailure, captureLimit, hostError } from './session-bindings.ts'
import { bindHandleMethods } from './bind-handle-methods.ts'
import { agentPolicy, requireAgentRuntime } from './agent-policy.ts'
import { graphHooks } from './history-freeze.ts'
import { deepFreeze } from '../../primitives/index.ts'
import { projectStoredHistory, projectStoredMessages } from '../../agent/history/project.ts'
import type { HistoryEvent, HistoryLimits, HistorySnapshot, ResolvedHistoryLimits } from '../../agent/history/types.ts'
import { historyByteLength, resolveHistoryLimits, serializedBytes,
  serializedHistory } from '../../agent/history/config.ts'
import { countImages, resolveImageRetention, type ImageRetentionOptions } from '../../agent/history/image-retention.ts'
import { preRetentionLimits, pruneEvents, pruneSnapshotImages } from '../../agent/history/image-retention-storage.ts'
import { cloneHistoryValue, excludeHostClone, freezeDetachedHistory, historyJournalHooks, invalidateJournalRange,
  usesNativeHistoryClone, trackHistoryJournal } from '../../agent/history/journal-indexes.ts'
import { cloneAndMeasureHistoryCandidate, historyTextReader, measureHistoryCandidate, onlyAppends,
  readHistorySizes } from './history-batch.ts'
import type { History } from '../../agent/history/history.ts'

/** Host state Rust keeps for each public History without extending its life. */
export const histories = new WeakMap<History, { limits: ResolvedHistoryLimits }>()

const hooks = () => ({ ...graphHooks, histories, bindHandleMethods, agentPolicy, deepFreeze, captureLimit,
  captureFailure, hostError,
  projectStoredHistory, projectStoredMessages, resolveHistoryLimits, historyImageEffects, countImages,
  resolveImageRetention, preRetentionLimits, pruneEvents, pruneSnapshotImages, serializedBytes, serializedHistory,
  historyByteLength, cloneHistoryValue, excludeHostClone, freezeDetachedHistory, invalidateJournalRange,
  usesNativeHistoryClone, historyJournalHooks, trackHistoryJournal, historyTextReader, measureHistoryCandidate,
  cloneAndMeasureHistoryCandidate, onlyAppends, readHistorySizes,
  /** If the application has replaced neither the clone nor the freeze of the host. */
  intrinsicHosts() {
    const { cloneForIndexing, freezeEntries } = historyJournalHooks
    return cloneForIndexing !== undefined && globalThis.structuredClone === cloneForIndexing
      && Object.freeze === freezeEntries
  },
  readHistoryEvents: (writes: readonly { event: HistoryEvent }[]) => writes.map(write => write.event) })
let host: ReturnType<typeof hooks> | undefined

export type HistoryHost = Pick<History, 'append' | 'appendBatch' | 'entries' | 'messages' | 'surface' | 'generation'
  | 'snapshot' | 'configureImageRetention' | 'imageRetentionPolicy' | 'imageRetentionSnapshot' | 'recordImageRetention'>

export function createHistoryHost(owner: History, limits: HistoryLimits): HistoryHost {
  const runtime = requireAgentRuntime()
  return runtime.coreJsGlue('historyHost', ['admit', host ??= hooks(), owner, limits, runtime]) as HistoryHost
}
export function restoreHistoryHost(snapshot: HistorySnapshot, limits: HistoryLimits,
  retention: ImageRetentionOptions | undefined,
  create: (limits: HistoryLimits) => HistoryHost): History {
  return requireAgentRuntime().coreJsGlue('historyHost', ['restore', host ??= hooks(), snapshot, limits, retention,
    create]) as History
}
