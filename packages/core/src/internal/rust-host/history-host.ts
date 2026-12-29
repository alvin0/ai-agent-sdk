import { historyImageEffects } from './history-images.ts'
import { captureFailure, captureLimit, hostError } from './session-bindings.ts'
import { bindHandleMethods } from './bind-handle-methods.ts'
import { agentPolicy, requireAgentRuntime } from './agent-policy.ts'
import { graphHooks } from './history-freeze.ts'
import { deepFreeze } from '../../primitives/index.ts'
import { projectStoredHistory, projectStoredMessages } from '../../agent/history/project.ts'
import type { HistoryEntry, HistoryEvent, HistoryLimits, HistorySnapshot, ResolvedHistoryLimits }
  from '../../agent/history/types.ts'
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

const hooks = () => ({ ...graphHooks, histories, bindHandleMethods, agentPolicy, deepFreeze,
  captureFailure,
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

type Admission = { limits: ResolvedHistoryLimits; generation: number; error?: Parameters<typeof hostError>[0] }
type Runtime = ReturnType<typeof requireAgentRuntime> & {
  historyAdmission(input: string): string
  RunHistoryHandle: unknown
}
let defaults: Admission | undefined

function admit(values: readonly unknown[]): Admission {
  const runtime = requireAgentRuntime() as Runtime
  const data = runtime.historyAdmission(JSON.stringify(values.map(captureLimit)))
  const plan = JSON.parse(data) as Admission
  if (plan.error) throw hostError(plan.error)
  Object.freeze(plan.limits)
  return plan
}

function journal(owner: History, plan: Admission) {
  const runtime = requireAgentRuntime() as Runtime
  return runtime.coreJsGlue('historyHost',
    ['open', host ??= hooks(), owner, plan, plan.limits, runtime.RunHistoryHandle]) as HistoryHost
}

// The initial view can be read and shared before there is a journal. Only a mutation needs the write port.
class EmptyHistory implements HistoryHost {
  private current?: HistoryHost
  private empty: ReturnType<History['entries']> | undefined
  private projected = false

  constructor(private readonly owner: History) {}

  private open() {
    this.empty = undefined
    return this.current ??= journal(this.owner, defaultAdmission())
  }

  append(...args: Parameters<History['append']>) {
    // A failed first clone does not invalidate a view already handed to the application.
    const host = this.current ??= journal(this.owner, defaultAdmission())
    const entry = host.append(...args)
    this.empty = undefined
    return entry
  }
  appendBatch(...args: Parameters<History['appendBatch']>) { return this.open().appendBatch(...args) }
  configureImageRetention(...args: Parameters<History['configureImageRetention']>) {
    this.open().configureImageRetention(...args)
  }
  recordImageRetention(...args: Parameters<History['recordImageRetention']>) {
    this.open().recordImageRetention(...args)
  }
  imageRetentionSnapshot() { return this.current?.imageRetentionSnapshot() }
  imageRetentionPolicy() { return this.current?.imageRetentionPolicy() }
  entries() {
    if (this.empty) return this.empty
    if (this.current) return this.current.entries()
    if (this.projected || Object.freeze !== graphHooks.freeze) return graphHooks.snapshot([])
    return this.empty ??= graphHooks.snapshot([])
  }
  // Once projected, the public journal returns a fresh slice on every read.
  private projection(): HistoryEntry[] {
    this.empty = undefined
    this.projected = true
    return []
  }
  generation() { return this.current?.generation() ?? 0 }
  messages() { return this.current ? this.open().messages() : projectStoredMessages(this.projection(), false) }
  surface() { return this.current ? this.open().surface() : projectStoredHistory(this.projection(), false) }
  snapshot(): HistorySnapshot {
    if (this.current) return this.open().snapshot()
    return freezeDetachedHistory(structuredClone({ version: 1 as const, entries: this.projection() }))
  }
}

function defaultAdmission() {
  return defaults ??= admit([undefined, undefined, undefined])
}

export function createHistoryHost(owner: History, limits: HistoryLimits): HistoryHost {
  const maxEntries = limits.maxEntries
  const maxEntryBytes = limits.maxEntryBytes
  const maxBytes = limits.maxBytes
  if (maxEntries === undefined && maxEntryBytes === undefined && maxBytes === undefined) {
    histories.set(owner, { get limits() { return defaultAdmission().limits } })
    return new EmptyHistory(owner)
  }
  const plan = admit([maxEntries, maxEntryBytes, maxBytes])
  histories.set(owner, { limits: plan.limits })
  return journal(owner, plan)
}

export function restoreHistoryHost(snapshot: HistorySnapshot, limits: HistoryLimits,
  retention: ImageRetentionOptions | undefined,
  create: (limits: HistoryLimits) => HistoryHost): History {
  return requireAgentRuntime().coreJsGlue('historyHost', ['restore', host ??= hooks(), snapshot, limits, retention,
    create]) as History
}
