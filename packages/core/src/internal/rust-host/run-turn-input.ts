import type { History, HistorySnapshot } from "../../agent/history/history.ts"
import type { AgentInput } from "../../agent/session-contract.ts"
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
  // A journal write would interrupt this turn. Queue follow-ups for the next wake.
  const route = routes.get(history)
  if (!route) return undefined
  if (typeof input !== "string" && input.role !== "user") throw new TypeError("agent input message must have role user")
  route.injected = true
  return route.port.inject(JSON.stringify({ input, id: runTraceId() }))
}

export function hasOwnedTurnInput(history: History): boolean | undefined {
  const route = routes.get(history)
  return route?.injected ? route.port.hasUnansweredInput() : undefined
}

export function snapshotOwnedTurnInput(history: History, snapshot: HistorySnapshot): HistorySnapshot {
  const route = routes.get(history)
  if (!route?.injected) return snapshot
  const { history: { queued } } = JSON.parse(route.port.checkpoint()) as { history: { queued: HistorySnapshot["entries"] } }
  if (!queued?.length) return snapshot
  const entries = snapshot.entries.concat(queued)
  return deepFreeze({ ...snapshot, entries })
}
