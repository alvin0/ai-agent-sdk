import { consumeInitialHistory } from "./initial-history.ts"
import { History } from "../../agent/history/history.ts"
import { historyJournalHooks } from "../../agent/history/journal-indexes.ts"
import { isLosslessHistoryClone, isLosslessJsonValue } from "../../primitives/json-check.ts"
import { retainedHistoryLimits } from "./history-host.ts"
import { linkedHistory, type SessionHistoryPort } from "./run-engine-history.ts"

type HistoryHandle = new (config: string) => SessionHistoryPort
const stateMethods = [
  "append", "appendBatch", "entries", "messages", "surface", "generation", "imageRetentionPolicy",
  "imageRetentionSnapshot", "configureImageRetention", "recordImageRetention",
] as const
const implementations = stateMethods.map(method => History.prototype[method])
const snapshot = History.prototype.snapshot

function ownsHistoryState(owner: History): boolean {
  return owner instanceof History && stateMethods.every((method, index) => owner[method] === implementations[index])
}

export function callerHistorySnapshot(owner: History) {
  return owner.snapshot === snapshot ? undefined : owner.snapshot.bind(owner)
}

const histories = new WeakMap<History, SessionHistoryPort>()

/** Turn and session entry points share the same Rust journal for each public History. */
export function sharedRunHistory(owner: History, create: HistoryHandle): SessionHistoryPort | undefined {
  const retained = histories.get(owner)
  if (retained !== undefined) return retained
  if (!ownsHistoryState(owner) || owner.imageRetentionPolicy() !== undefined ||
      Object.getOwnPropertyDescriptor(owner, "host")?.writable !== true) return undefined
  const limits = retainedHistoryLimits(owner)
  if (limits === undefined) return undefined
  const initial = consumeInitialHistory(owner)
  const entries = initial?.rows ?? owner.entries()
  const restored = { version: 1, entries }
  if (!initial && !isLosslessJsonValue(restored) && !isLosslessHistoryClone(restored, historyJournalHooks.cloneForIndexing)) return undefined
  const journal = initial?.journal ?? new create(JSON.stringify({ limits, restored }))
  // Keep the original journal generation across egress materialization and retain
  // existing row identity when a caller has already seen all or part of the log.
  const generationOffset = initial ? 0 : owner.generation() - journal.historyGeneration()
  let configured: History | undefined
  const configure = () => configured ??= History.fromSnapshot(owner.snapshot(), limits)
  linkedHistory(journal, () => configured, configure, owner, entries, generationOffset)
  histories.set(owner, journal)
  return journal
}
