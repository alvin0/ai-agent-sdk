import { History } from "../../agent/history/history.ts"
import { imagePlaceholderHandle, resolveImageRetention } from "../../agent/history/image-retention.ts"
import { historyJournalHooks } from "../../agent/history/journal-indexes.ts"
import { isLosslessHistoryClone, isLosslessJsonValue } from "../../primitives/json-check.ts"
import { requireAgentRuntime } from "./agent-policy.ts"
import { histories } from "./history-host.ts"
import { linkedHistoryHost } from "./run-engine-history.ts"
import type { SessionHistoryPort } from "./run-ports.ts"

const stateMethods = [
  "append", "appendBatch", "entries", "messages", "surface", "generation", "imageRetentionPolicy",
  "imageRetentionSnapshot", "configureImageRetention", "recordImageRetention",
] as const
const implementations = stateMethods.map(method => History.prototype[method])
const snapshot = History.prototype.snapshot

export function callerHistorySnapshot(owner: History) {
  return owner.snapshot === snapshot ? undefined : owner.snapshot.bind(owner)
}

const hooks = {
  ...linkedHistoryHost, histories, imagePlaceholderHandle, resolveImageRetention,
  ownsHistoryState: (owner: History) =>
    owner instanceof History && stateMethods.every((method, index) => owner[method] === implementations[index]),
  isLossless: (value: object) =>
    isLosslessJsonValue(value) || isLosslessHistoryClone(value, historyJournalHooks.cloneForIndexing),
}

/** Rust decides whether a caller's History can share its journal with a run. */
export function sharedRunHistory(owner: History, create: new (config: string) =>
  SessionHistoryPort): SessionHistoryPort | undefined {
  return requireAgentRuntime().coreJsGlue("historyHost", ["share", hooks, owner, create]) as SessionHistoryPort
    | undefined
}
