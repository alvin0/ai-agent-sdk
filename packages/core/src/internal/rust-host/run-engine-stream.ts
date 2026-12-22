import { deferred } from "./executor.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import type { Publication } from "./run-host-executor.ts"
import type { RunEventsHandle } from "./run-ports.ts"
import { AgentRunError } from "../../agent/accounting/error.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { ToolSourceRunReference } from "../../agent/tool/source-types.ts"
import type { AgentResponse } from "../../agent/session-contract.ts"
import type { RuntimeSessionRunHandle } from "./agent-session-runtime-binding.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"
import { runEventIterator } from "./run-event-iterator.ts"

export type { RunEventsHandle } from "./run-ports.ts"

const readers = new WeakSet<RunEventsHandle>()

export function awaitingBatch(events: RunEventsHandle): boolean {
  const queue = events.attached as (NonNullable<RunEventsHandle["attached"]> & { buffered?: () => number }) | undefined
  return queue ? queue.drained && !queue.buffered?.() : readers.has(events)
}

export function streamDelivery(
  events: RunEventsHandle, controller: AbortController, sealing?: AbortController, waitsForSources?: boolean, waitsForEnd?: boolean,
) {
  const sources = waitsForSources ? deferred<readonly ToolSourceRunReference[]>() : undefined
  const sourceSnapshots = (references: readonly ToolSourceRunReference[]) => sources?.resolve(references)
  // The first take establishes the initial reader. Subsequent reads
  // piggyback demand on resume unless Rust has notified a buffered batch.
  let readable = true
  let wake: (() => void) | undefined
  let failure: { reason: unknown } | undefined
  let opened = false
  let disposed = false
  let stopped = false
  let published: AgentRunEvent[] | undefined
  let terminalBatch = "null"
  let closingEvents: AgentRunEvent[] | undefined
  function closingEvent(event: AgentRunEvent) {
    closingEvents = requireRustRuntime().coreJsGlue("streamClosing", [stopped, closingEvents, event]) as typeof closingEvents
  }
  let buffered: (() => number) | undefined
  async function publishWindows(batch: AgentRunEvent[], packet: Publication) {
    let offset = 0
    while (!stopped && offset < batch.length) {
      const pending = (published?.length ?? 0) + (buffered?.() ?? 0)
      const window = requireRustRuntime().coreJsGlue("streamWindow", [packet, offset, pending]) as AgentRunEvent[] | undefined
      if (!window) return
      for await (const event of window) {
        if (stopped) return
        notify([event])
        offset++
        await Promise.resolve()
      }
    }
  }

  const notify = (batch?: AgentRunEvent[], packet?: Publication): void | Promise<void> => {
    if (packet && "eventAdmission" in packet && batch) {
      return publishWindows(batch, packet)
    }
    if (batch !== undefined && !stopped) {
      if (events.attached) events.attached.drained = false
      if (!published) published = batch
      else for (const event of batch) published.push(event)
    }
    if (!events.attached) readers.delete(events)
    if (batch === undefined) readable = true
    const waiting = wake
    wake = undefined
    waiting?.()
  }

  const stop = () => {
    published = undefined
    terminalBatch = "null"
    if (disposed || stopped) return
    stopped = true
    controller.abort(effectReceipt<Error>("stopStream"))
    events.close(true)
    notify()
  }
  const expose = (runId: string, traceId: string, result: Promise<AgentResponse>): RuntimeSessionRunHandle => {
    let terminal = false
    const report = result.then(
      response => { terminal = true; return response.report },
      error => {
        terminal = true
        return effectReceipt<AgentResponse["report"]>("rejectedReport", error, AgentRunError)
      },
    )
    // A late consumer can drain the final encoded batch without retaining the Rust queue.
    function settleEvents() {
      try {
        if (failure !== undefined) events.close(false)
        terminalBatch = events.take() || "null"
      } finally {
        disposed = true
        events.free?.()
        notify()
      }
    }
    const eventsSettled = result.then(settleEvents, reason => {
      failure = { reason }
      settleEvents()
    })
    const toolSourceSnapshots = sources?.promise ?? report.then(record => record.toolSourceSnapshots)
    if (sources) void report.then(record => sources.resolve(record.toolSourceSnapshots), sources.reject)
    void toolSourceSnapshots.catch(() => {})

    async function drain(cancel: boolean) {
      if (cancel) stop()
      await result.catch(() => undefined)
      if (failure !== undefined) {
        const rejection = requireRustRuntime().coreJsGlue("streamDrain", [cancel, stopped, failure]) as typeof failure | undefined
        if (rejection) throw rejection.reason
      }
    }

    return Object.freeze({
      runId, traceId, result, report, eventsSettled,
      toolSourceSnapshots,
      abort(reason?: unknown) {
        if (terminal || controller.signal.aborted) return
        controller.abort(effectReceipt<Error>("abortStream", diagnosticErrorCode(reason)))
      },
      seal: () => {
        if (terminal) return report
        stopped = true
        const failure = effectReceipt<Error>("sealStream")
        sealing?.abort(failure)
        controller.abort(failure)
        return report
      },
      [Symbol.asyncIterator]() {
        const rejection = requireRustRuntime().coreJsGlue("streamConsumer", [opened]) as string | undefined
        if (rejection !== undefined) return unavailable(rejection)
        opened = true
        return runEventIterator({
          observeBuffer(remaining) {
            buffered = remaining
            if (events.attached) Object.assign(events.attached, { buffered })
          },
          read: () => {
            if (published !== undefined) {
              const batch = published
              published = undefined
              if (events.attached) events.attached.drained = true
              return batch
            }
            if (!disposed) {
              if (!readable) return ""
              readable = false
              const batch = events.take()
              return waitsForEnd && batch === "null" ? "" : batch
            }
            const batch = closingEvents === undefined ? terminalBatch :
              requireRustRuntime().coreJsGlue("streamTail", [terminalBatch, closingEvents]) as string | AgentRunEvent[]
            if (typeof batch === "string") terminalBatch = "null"
            else closingEvents = undefined
            return batch
          },
          wait: () => new Promise<void>(resolve => {
            if (!events.attached) readers.add(events)
            wake = resolve
          }),
          finish: () => drain(false),
          stop: () => drain(true),
        })
      },
    })
  }

  return { notify, expose, sourceSnapshots, closingEvent }
}

async function* unavailable(message: string): AsyncGenerator<AgentRunEvent> {
  throw new Error(message)
}
