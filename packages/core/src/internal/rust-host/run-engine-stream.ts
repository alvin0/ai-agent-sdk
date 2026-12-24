import { deferred } from "./executor.ts"
import type { Publication } from "./run-host-executor.ts"
import type { RunEventsHandle } from "./run-ports.ts"
import { AgentRunError } from "../../agent/accounting/error.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { ToolSourceRunReference } from "../../agent/tool/source-types.ts"
import type { AgentResponse } from "../../agent/define/session-contract.ts"
import type { RuntimeSessionRunHandle } from "./agent-session-runtime-binding.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"
import { runEventIterator } from "./run-event-iterator.ts"

export type { RunEventsHandle } from "./run-ports.ts"

const readers = new WeakSet<RunEventsHandle>()

function queue<T>(state: object, operation: string, ...args: unknown[]): T {
  return effectReceipt<T>("streamQueue", state, operation, ...args)
}

export function awaitingBatch(events: RunEventsHandle): boolean {
  return queue({ events, readers }, "awaiting")
}

export function streamDelivery(
  events: RunEventsHandle, controller: AbortController, sealing?: AbortController, waitsForSources?: boolean,
  waitsForEnd?: boolean,
) {
  const state = queue<object>({ events, controller, sealing, readers, waitsForEnd, deferred, windows,
    handle, iterate, unavailable, AgentRunError, diagnosticErrorCode }, "open", waitsForSources)
  return {
    notify: (batch?: AgentRunEvent[], packet?: Publication) => queue<void | Promise<void>>(state, "notify", batch,
      packet),
    expose: (runId: string, traceId: string, result: Promise<AgentResponse>) =>
      queue<RuntimeSessionRunHandle>(state, "expose", runId, traceId, result),
    sourceSnapshots: (references: readonly ToolSourceRunReference[]) => queue<void>(state, "sources", references),
    closingEvent: (event: AgentRunEvent) => queue<void>(state, "closing", event),
  }
}

async function windows(state: object, batch: AgentRunEvent[], packet: Publication) {
  let offset = 0
  for (;;) {
    const window = queue<AgentRunEvent[] | undefined>(state, "window", batch, packet, offset)
    if (!window) return
    for await (const event of window) {
      if (!queue<boolean>(state, "publish", event)) return
      offset++
      await Promise.resolve()
    }
  }
}

function handle(state: object, owner: object, fields: { result: Promise<AgentResponse> }) {
  return Object.freeze({
    ...fields,
    abort(reason?: unknown) { queue(state, "abort", owner, reason) },
    seal: () => queue(state, "seal", owner),
    [Symbol.asyncIterator]() { return queue(state, "iterator", fields.result) },
  })
}

function iterate(state: object, result: Promise<AgentResponse>) {
  async function drain(cancel: boolean) {
    queue(state, "drain", cancel)
    await result.catch(() => undefined)
    queue(state, "done", cancel)
  }
  return runEventIterator({
    observeBuffer(remaining) { queue(state, "observe", remaining) },
    read: () => queue<string | AgentRunEvent[]>(state, "read"),
    wait: () => new Promise<void>(resolve => queue(state, "wait", resolve)),
    finish: () => drain(false),
    stop: () => drain(true),
  })
}

async function* unavailable(message: string): AsyncGenerator<AgentRunEvent> {
  throw new Error(message)
}
