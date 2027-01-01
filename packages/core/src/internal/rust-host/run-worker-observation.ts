import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"
import type { AgentResponse } from "../../agent/define/session-contract.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { consumeWithObserver } from "./run-engine-observer.ts"
import { streamDelivery, type RunEventsHandle } from "./run-engine-stream.ts"

type Constructor = new (maxEvents: number, maxBytes: number) => RunEventsHandle

export interface WorkerObservation { maxEvents: number; maxBytes: number; timeoutMs: number }

/** Open a public event queue only when the team has a worker observer. */
export function openWorkerObservation(
  parent: AbortSignal,
  receive: (event: AgentRunEvent) => void | Promise<void>,
  { maxEvents, maxBytes, timeoutMs }: WorkerObservation,
) {
  const { RunEventsHandle } = requireRustRuntime() as { RunEventsHandle?: Constructor }
  if (RunEventsHandle === undefined) throw new Error("Missing Rust worker events binding")
  const controller = new AbortController()
  const scope = runAbortScope(controller, parent)
  const events = new RunEventsHandle(maxEvents, maxBytes)
  const delivery = streamDelivery(events, controller)
  return {
    signal: scope.signal,
    events,
    notify: delivery.notify,
    notifyProgram: delivery.notifyProgram,
    settled: delivery.settled,
    async deliver(runId: string, traceId: string, result: Promise<AgentResponse>) {
      await consumeWithObserver(delivery.expose(runId, traceId, result), receive, timeoutMs)
    },
    dispose: scope.dispose,
  }
}
