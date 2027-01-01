import { History } from "../../agent/history/history.ts"
import { imagePlaceholderHandle, resolveImageRetention } from "../../agent/history/image-retention.ts"
import { historyJournalHooks } from "../../agent/history/journal-indexes.ts"
import { isLosslessHistoryClone, isLosslessJsonValue } from "../../primitives/json-check.ts"
import { requireAgentRuntime } from "./agent-policy.ts"
import { histories } from "./history-host.ts"
import { linkedHistoryHost } from "./run-engine-history.ts"
import type { SessionHistoryPort } from "./run-ports.ts"

const stateMethods = [
  "snapshot", "append", "appendBatch", "entries", "messages", "surface", "generation", "imageRetentionPolicy",
  "imageRetentionSnapshot", "recordImageRetention",
] as const
const implementations = stateMethods.map(method => History.prototype[method])
const snapshot = History.prototype.snapshot
const attached = new WeakSet<History>()

export function callerHistorySnapshot(owner: History) {
  return owner.snapshot === snapshot ? undefined : owner.snapshot.bind(owner)
}

export const callerJournal = (owner: History) =>
  attached.has(owner) || (owner instanceof History &&
    stateMethods.some((method, index) => owner[method] !== implementations[index]))

const hooks = {
  ...linkedHistoryHost, imagePlaceholderHandle, resolveImageRetention,
  isLossless: (value: object) =>
    isLosslessJsonValue(value) || isLosslessHistoryClone(value, historyJournalHooks.cloneForIndexing),
}

/** Own method overrides and non-writable hosts stay attached to the original object. */
export function sharedRunHistory(owner: History, create: new (config: string) =>
  SessionHistoryPort): SessionHistoryPort | undefined {
  const runtime = requireAgentRuntime()
  const record = histories.get(owner)
  if (!record) return
  const port = record.port
  if (callerJournal(owner)) {
    return runtime.coreJsGlue("historyHost", ["share", hooks, owner, create, record.limits, true]) as SessionHistoryPort
  }
  if (port !== undefined) return port
  if (!Object.getOwnPropertyDescriptor(owner, "host")?.writable) return
  const { limits } = record
  const policy = owner.imageRetentionPolicy()
  const { initial } = record
  record.initial = undefined
  const shared = runtime.coreJsGlue("historyHost", [
    "share", hooks, owner, create, limits, false, policy, initial,
  ]) as SessionHistoryPort | undefined
  if (shared && "callerHistory" in shared) attached.add(owner)
  else if (shared !== undefined) record.port = shared
  return shared
}
