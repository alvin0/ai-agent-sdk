import { bindHandleMethods } from "./bind-handle-methods.ts"
import { requireAgentRuntime } from "./agent-policy.ts"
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
  return requireAgentRuntime().coreJsGlue('historyHost', ['initial', {
    bindHandleMethods, captureFirst, capturePlain, captureGraph, consumeInitialHistory, captureFailure,
    validateEntries, historyByteLength, serializedHistory, usesNativeHistoryClone, historyJournalHooks,
    admitted, owner, admission, Handle, create, frozen: new FrozenEntries(),
    firstPacket: (facts: number, arrays: number, packet: string) =>
      `[${JSON.stringify(admission.limits)},${facts},${arrays},${packet}]`,
  }]) as HistoryHost
}
