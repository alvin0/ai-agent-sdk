import { effectReceipt } from "./run-effect-binding.ts"
import type { History, HistorySnapshot } from "../../agent/history/history.ts"
import type { AgentInput } from "../../agent/define/session-contract.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { runTraceId } from "./run-entropy.ts"
import type { TurnEngine } from "./run-ports.ts"

const routes = new WeakMap<History, { port: TurnEngine; injected: boolean }>()

export function openTurnInput(owner: History, port: TurnEngine): () => void {
  const route = { port, injected: false }
  routes.set(owner, route)
  return () => {
    if (routes.get(owner) === route) routes.delete(owner)
  }
}

export function injectOwnedTurn(history: History, input: AgentInput): number | undefined {
  return effectReceipt("injectTurn", { routes, history, input, runTraceId })
}

export function hasOwnedTurnInput(history: History): boolean | undefined {
  return effectReceipt("hasTurnInput", { routes, history })
}

export function snapshotOwnedTurnInput(history: History, snapshot: HistorySnapshot): HistorySnapshot {
  return effectReceipt("snapshotTurnInput", { routes, history, snapshot, deepFreeze })
}
