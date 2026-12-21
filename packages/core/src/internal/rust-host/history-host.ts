import { historyImageEffects } from './history-images.ts'
import { initialHistory } from './initial-history.ts'
import { captureLimit, hostError, type Diagnostic } from './session-bindings.ts'
import { appendSurface, assistantKind } from './history-window.ts'
import { bindHandleMethods } from './bind-handle-methods.ts'
import { agentPolicy, requireAgentRuntime } from './agent-policy.ts'
import { deepFreeze } from '../../primitives/index.ts'
import { projectStoredHistory, projectStoredMessages } from '../../agent/history/project.ts'
import type { HistoryEntry, HistoryEvent, HistoryLimits, HistorySnapshot, ResolvedHistoryLimits } from '../../agent/history/types.ts'
import { resolveHistoryLimits, serializedBytes } from '../../agent/history/config.ts'
import { countImages, resolveImageRetention, type ImageRetentionOptions } from '../../agent/history/image-retention.ts'
import { preRetentionLimits, pruneEvents, pruneSnapshotImages } from '../../agent/history/image-retention-storage.ts'
import { snapshotEntries, assertEntriesWithinLimits, emptyValidationState, cloneValidationState,
  admitHistoryEntry, validateEntries } from '../../agent/history/validation.ts'
import { cloneHistoryValue, excludeHostClone, freezeDetachedHistory, historyJournalHooks, invalidateJournalRange,
  usesNativeHistoryClone, trackHistoryJournal } from '../../agent/history/journal-indexes.ts'
import { cloneAndMeasureHistoryCandidate, historyTextReader, measureHistoryCandidate } from './history-batch.ts'
import type { History } from '../../agent/history/history.ts'

const hooks = () => ({ bindHandleMethods, agentPolicy, deepFreeze, projectStoredHistory, projectStoredMessages, resolveHistoryLimits,
  historyImageEffects, countImages, resolveImageRetention, preRetentionLimits, pruneEvents, pruneSnapshotImages,
  snapshotEntries, assertEntriesWithinLimits, emptyValidationState, cloneValidationState, admitHistoryEntry,
  serializedBytes, validateEntries, cloneHistoryValue, excludeHostClone, freezeDetachedHistory,
  invalidateJournalRange, usesNativeHistoryClone, historyJournalHooks, trackHistoryJournal, readHistoryEvents,
  historyCommitFacts, pushHistoryRows, historyTextReader, measureHistoryCandidate, cloneAndMeasureHistoryCandidate })

function readHistoryEvents(writes: readonly { event: HistoryEvent }[]): HistoryEvent[] {
  return writes.map(write => write.event)
}

function historyCommitFacts(rows: readonly HistoryEntry[]): Uint8Array {
  const { hostClones } = historyJournalHooks
  const flags = new Uint8Array(rows.length)
  for (let index = 0; index < rows.length; index++) {
    const row = rows[index]!
    if (hostClones.has(row)) { flags[index] = 4; break }
    flags[index] = Number(row.surfaceOp !== appendSurface) | (Number(row.event.kind === assistantKind) << 1)
    if (flags[index]) break
  }
  return flags
}

function pushHistoryRows(log: HistoryEntry[], rows: readonly HistoryEntry[], push: typeof Array.prototype.push): void {
  for (let start = 0; start < rows.length; start += 512) {
    Reflect.apply(push, log, rows.slice(start, start + 512))
  }
}

type HistoryHost = Pick<History, 'append' | 'appendBatch' | 'entries' | 'messages' | 'surface' | 'generation'
  | 'snapshot' | 'configureImageRetention' | 'imageRetentionPolicy' | 'imageRetentionSnapshot' | 'recordImageRetention'>
export type { HistoryHost }

const historyLimits = new WeakMap<History, ResolvedHistoryLimits>()

export function retainedHistoryLimits(owner: History): ResolvedHistoryLimits | undefined {
  return historyLimits.get(owner)
}

export function createHistoryHost(owner: History, limits: HistoryLimits): HistoryHost {
  const runtime = requireAgentRuntime() as ReturnType<typeof requireAgentRuntime> & {
    historyAdmission(packet: string): string
    RunHistoryHandle: Parameters<typeof initialHistory>[2]
  }
  const fields = [limits.maxEntries, limits.maxEntryBytes, limits.maxBytes].map(captureLimit)
  const packet = runtime.historyAdmission(JSON.stringify(fields))
  const admission = JSON.parse(packet) as Parameters<typeof initialHistory>[1] & { limits: ResolvedHistoryLimits; error?: Diagnostic }
  if (admission.error) throw hostError(admission.error)
  const resolved = Object.freeze(admission.limits)
  historyLimits.set(owner, resolved)
  return initialHistory(owner, admission, runtime.RunHistoryHandle, transfer => {
    const lifecycle = {
      ...hooks(), resolveHistoryLimits: () => resolved,
      measureHistoryCandidate: (...args: Parameters<typeof measureHistoryCandidate>) => transfer.seed ?? measureHistoryCandidate(...args),
      cloneAndMeasureHistoryCandidate: (...args: Parameters<typeof cloneAndMeasureHistoryCandidate>) => {
        const detached = transfer.seed
        transfer.seed = undefined
        return detached ?? cloneAndMeasureHistoryCandidate(...args)
      },
    }
    return runtime.coreJsGlue('historyHost', ['create', lifecycle, owner, resolved]) as HistoryHost & {
      hydrate(input: unknown): History
    }
  })
}
export function restoreHistoryHost(snapshot: HistorySnapshot, limits: HistoryLimits, retention: ImageRetentionOptions | undefined,
  create: (limits: HistoryLimits) => HistoryHost): History {
  return requireAgentRuntime().coreJsGlue('historyHost', ['restore', hooks(), snapshot, limits, retention, create]) as History
}
