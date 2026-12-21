import { captureFailure } from './session-bindings.ts'
import type { History } from '../../agent/history/history.ts'
import { historyJournalHooks, usesNativeHistoryClone } from '../../agent/history/journal-indexes.ts'
import type { HistoryEntry } from '../../agent/history/types.ts'
import { validateEntries } from '../../agent/history/validation.ts'
import { historyByteLength, serializedHistory } from '../../agent/history/config.ts'
import { captureGraph, capturePlain, FrozenEntries } from './history-freeze.ts'
import type { HistoryHost } from './history-host.ts'
import type { SessionHistoryPort } from './run-engine-history.ts'

type Handle = SessionHistoryPort & {free?(): void; captureReceipt(input: string, facts: number, arrays: number): string}
type HistoryFactory = {
  new (packet: string, receipt: { unsupported?: boolean }): Handle
  captureFirst?(packet: string): Handle | undefined
}

// WASM can return a nullable handle directly. N-API initializes the JS
// receiver in place and reports unsupported input on a separate output.
export function captureFirst(Handle: HistoryFactory, packet: string): Handle | undefined {
  if (Handle.captureFirst) return Handle.captureFirst(packet)
  const receipt: { unsupported?: boolean } = Object.create(null)
  const handle = new Handle(packet, receipt)
  return receipt.unsupported ? undefined : handle
}

type Seed = readonly [HistoryEntry, number]
type Factory = (transfer: {seed?: Seed | undefined}) => HistoryHost & { hydrate(input: unknown): History }

const admitted = new WeakMap<History, {journal: Handle; rows: HistoryEntry[]}>()
export function consumeInitialHistory(owner: History) {
  const initial = admitted.get(owner)
  admitted.delete(owner)
  return initial
}

/** Detached appends can enter the same Rust journal the turn will borrow.
 * More elaborate journal operations adopt the original frozen rows, including
 * their identities, without observing the source event again. */
export function initialHistory(owner: History,
  admission: { limits: object; first: number; afterFirst: number; generation: number; surface: HistoryEntry['surfaceOp'] },
  Handle: HistoryFactory, create: Factory): HistoryHost {
  let seq = admission.first
  let current: ReturnType<Factory> | undefined
  const frozen = new FrozenEntries()
  const { rows } = frozen
  let journal: Handle | undefined
  let bytes = 0
  let reading = false
  const transfer: {seed?: Seed | undefined} = {}
  function materialize() {
    if (current) return current
    const host = create(transfer)
    if (rows.length) host.hydrate({ entries: rows, bytes, validation: validateEntries(rows) })
    consumeInitialHistory(owner)?.journal.free?.()
    journal = undefined
    frozen.clear()
    return current = host
  }
  const host = {
    append(event, surfaceOp = admission.surface) {
      if (reading || current || !usesNativeHistoryClone() || !globalThis.structuredClone || Object.freeze !== historyJournalHooks.freezeEntries) {
        return materialize().append(event, surfaceOp)
      }
      reading = true
      try {
        return capture(event, surfaceOp)
      } finally {
        reading = false
      }
    },
    appendBatch: writes => materialize().appendBatch(writes),
    entries: () => current ? current.entries() : frozen.snapshot(),
    generation: () => current?.generation() ?? admission.generation,
    imageRetentionPolicy: () => current?.imageRetentionPolicy(),
    imageRetentionSnapshot: () => current?.imageRetentionSnapshot(),
    messages: () => materialize().messages(),
    surface: () => materialize().surface(),
    snapshot: () => materialize().snapshot(),
    configureImageRetention: input => materialize().configureImageRetention(input),
    recordImageRetention: metrics => materialize().recordImageRetention(metrics),
    hydrate: (input: unknown) => materialize().hydrate(input),
  } satisfies ReturnType<Factory>
  return host

  function capture(event: HistoryEntry['event'], surfaceOp: HistoryEntry['surfaceOp']) {
    const source = { seq, event, surfaceOp }
    const captured = capturePlain(source)
    let row: HistoryEntry
    try { row = captured?.row ?? structuredClone(source) }
    catch (error) {
      let encoded: string | undefined
      try { encoded = JSON.stringify(source) }
      catch (cause) { captureFailure(false, error, { cause }) }
      captureFailure(encoded !== undefined, error)
    }
    const packet = serializedHistory(row)
    if (!current) {
      const graph = captured ?? captureGraph(row)
      if (journal) {
        const receipt = JSON.parse(journal.captureReceipt(packet, graph.facts, graph.arrays)) as [number, number] | null
        if (receipt) {
          ;[seq, bytes] = receipt
          return frozen.publish(row, graph.objects)
        }
      } else {
        journal = captureFirst(Handle, `[${JSON.stringify(admission.limits)},${graph.facts},${graph.arrays},${packet}]`)
        if (journal) {
          seq = admission.afterFirst
          bytes = historyByteLength(packet)
          admitted.set(owner, { journal, rows })
          return frozen.publish(row, graph.objects)
        }
      }
    }
    const host = materialize()
    transfer.seed = [row, historyByteLength(packet)]
    return host.append(row.event, row.surfaceOp)
  }
}
