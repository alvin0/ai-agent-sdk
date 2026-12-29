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
import type { SessionHistoryPort } from './run-ports.ts'

/** Host state Rust keeps for each public History without extending its life. */
export const histories = new WeakMap<History, {
  limits: ResolvedHistoryLimits
  initial?: { journal: Journal; rows: Row[] } | undefined
  port?: SessionHistoryPort
}>()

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

type Admission = {
  limits: ResolvedHistoryLimits
  generation: number
  first: number
  afterFirst: number
  surface: Surface
  error?: Parameters<typeof hostError>[0]
}
type Runtime = ReturnType<typeof requireAgentRuntime> & {
  historyAdmission(input: string): string
  RunHistoryHandle: Factory<Journal>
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

type Captured = ReturnType<typeof graphHooks.captureGraph>
type Journal = Parameters<typeof graphHooks.admitRow>[0] & SessionHistoryPort & { free?(): void }

type Factory<T> = { new (packet: string, receipt: object): T; captureFirst?(packet: string): unknown }

/** WASM returns a nullable handle. The native constructor reports unsupported input through its receipt. */
export function captureFirst<T>(factory: Factory<T>, packet: string): T | undefined {
  if (factory.captureFirst) return factory.captureFirst(packet) as T | undefined
  const receipt = Object.create(null) as { unsupported?: boolean }
  const handle = new factory(packet, receipt)
  return receipt.unsupported ? undefined : handle
}

type Materialized = HistoryHost & { hydrate(payload: unknown): History }
type Row = HistoryEntry
type Surface = Row['surfaceOp']

function detached(source: Row): Row {
  try { return structuredClone(source) }
  catch (original) {
    let encoded
    try { encoded = JSON.stringify(source) }
    catch (cause) { return captureFailure(false, original, { cause }) }
    return captureFailure(encoded !== undefined, original)
  }
}

/** The first append owns a candidate Rust journal. If a callback reenters this history,
 * transfer the already cloned row to the full host without visiting its getters again. */
class InitialHistory implements HistoryHost {
  private readonly api = host ??= hooks()
  private readonly runtime = requireAgentRuntime() as Runtime
  private readonly handle = this.runtime.RunHistoryHandle
  private readonly transfer: { seed?: [Row, number] } = {}
  private current?: Materialized
  private readonly view = { rows: [] as Row[], cached: undefined as readonly Row[] | undefined }
  private journal: Journal | undefined
  private reading = false
  private seq: number
  private bytes = 0

  constructor(private readonly owner: History, private readonly plan: Admission) {
    this.seq = plan.first
  }

  private open() {
    if (this.current) return this.current
    const { rows } = this.view
    const state = { owner: this.owner, limits: this.plan.limits, rows, transfer: this.transfer, bytes: this.bytes }
    const current = this.runtime.coreJsGlue('historyHost', ['materialize', this.api, state]) as Materialized
    this.journal = undefined
    rows.length = 0
    this.view.cached = undefined
    this.current = current
    return current
  }

  private admit(captured: Captured) {
    if (!this.journal) return this.first(captured)
    const encoded = graphHooks.admitRow(this.journal, captured)
    if (!encoded) return false
    const reply = JSON.parse(encoded) as [number, number] | null
    if (!reply) return false
    ;[this.seq, this.bytes] = reply
    return true
  }

  private first({ packet, facts, arrays }: Captured) {
    const input = `[${JSON.stringify(this.plan.limits)},${facts},${arrays},${packet}]`
    const journal = captureFirst(this.handle, input)
    if (!journal) return false
    this.journal = journal
    this.seq = this.plan.afterFirst
    this.bytes = historyByteLength(packet)
    histories.get(this.owner)!.initial = { journal, rows: this.view.rows }
    return true
  }

  private forward(row: Row, packet: string) {
    const active = this.open()
    this.transfer.seed = [row, historyByteLength(packet)]
    return active.append(row.event, row.surfaceOp)
  }

  private capture(event: HistoryEvent, surfaceOp: Surface) {
    let captured = graphHooks.capturePlain(this.seq, event, surfaceOp)
    if (!captured) {
      const row = detached({ seq: this.seq, event, surfaceOp })
      const packet = serializedHistory(row)
      if (this.current) return this.forward(row, packet)
      captured = graphHooks.captureGraph(row, packet)
    }
    if (!this.current && this.admit(captured)) return graphHooks.publishRow(this.view, captured)
    return this.forward(captured.row, captured.packet)
  }

  append(event: HistoryEvent, surfaceOp = this.plan.surface) {
    if (this.reading || this.current || !this.api.intrinsicHosts()) return this.open().append(event, surfaceOp)
    this.reading = true
    try { return this.capture(event, surfaceOp) }
    finally { this.reading = false }
  }

  entries() {
    if (this.current) return this.current.entries()
    if (this.view.cached) return this.view.cached
    const entries = graphHooks.snapshot(this.view.rows)
    if (Object.freeze === graphHooks.freeze) this.view.cached = entries
    return entries
  }

  generation() { return this.current?.generation() ?? this.plan.generation }
  imageRetentionPolicy() { return this.current?.imageRetentionPolicy() }
  imageRetentionSnapshot() { return this.current?.imageRetentionSnapshot() }
  appendBatch(...args: Parameters<History['appendBatch']>) { return this.open().appendBatch(...args) }
  configureImageRetention(...args: Parameters<History['configureImageRetention']>) {
    this.open().configureImageRetention(...args)
  }
  recordImageRetention(...args: Parameters<History['recordImageRetention']>) {
    this.open().recordImageRetention(...args)
  }
  messages() { return this.open().messages() }
  surface() { return this.open().surface() }
  snapshot() { return this.open().snapshot() }
  hydrate(payload: unknown) { return this.open().hydrate(payload) }
}

function journal(owner: History, plan: Admission): HistoryHost {
  return new InitialHistory(owner, plan)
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
