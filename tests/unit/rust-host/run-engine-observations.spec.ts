import { expect, it } from "vitest"
import {
  createCoreSpan, ModelAdapter, ModelRegistry, type ObservationEvent, type ObservationPort, type StreamChunk, type TraceId,
} from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

function fixture(port: ObservationPort) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Verified." }
      yield { type: "usage", usage: { inputTokens: 2, outputTokens: 1, totalTokens: 3 } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  return defineAgent({
    id: "observation-wave", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the fixture.", compaction: false,
  }).createSession({ registry, observation: port })
}

it("retains the observer correlation and shares one ordered sequence with the provider", async () => {
  const events: ObservationEvent[] = []
  const starts: Parameters<ObservationPort["openSpan"]>[0][] = []
  const session = fixture({
    mode: "operational",
    openSpan(input) {
      starts.push(input)
      return createCoreSpan(input)
    },
    capture(event) {
      events.push(event)
      return event.name === "sdk.agent.turn" && event.phase === "start"
        ? { eventId: "incorrect", status: "accepted", durable: false, boundary: "none" }
        : { eventId: event.eventId, status: "accepted", durable: false, boundary: "none" }
    },
  })
  try {
    const result = await session.run("Check the fixture.")
    expect(result.text).toBe("Verified.")
    expect(starts[0]?.name).toBe("sdk.agent.run")
    expect(events[0]?.name).toBe("sdk.agent.run")
    expect(events.at(-1)).toMatchObject({ name: "sdk.agent.run", phase: "end" })
    expect(events.map(event => event.sequence)).toEqual(events.map((_, index) => index + 1))
    expect(events.every(event => event.correlation.traceId === result.report.traceId)).toBe(true)
    expect(events.some(event => event.name === "sdk.model.call")).toBe(true)
    expect(result.report.delivery).toMatchObject({
      rejectedCritical: 1, pendingCritical: 0, acceptedCritical: events.length - 1,
      lastFailure: { type: "TypeError", message: "observation receipt eventId mismatch" },
    })
    expect(result.report.modelCalls.every(call => call.delivery.complete === false)).toBe(true)
  } finally {
    await session.close()
  }
})

it("retains the terminal report while an audit checkpoint is outstanding", async () => {
  const traceId = "1".repeat(32) as TraceId
  let checkpoint: ObservationEvent | undefined
  let acknowledge: (() => void) | undefined
  let reached: (() => void) | undefined
  const waiting = new Promise<void>(resolve => { reached = resolve })
  const session = fixture({
    mode: "audit",
    openSpan(input) {
      const span = createCoreSpan(input)
      if (input.name !== "sdk.agent.run") return span
      return {
        correlation: { ...span.correlation, traceId },
        traceparent: `00-${traceId}-${span.correlation.spanId}-01`,
        end: span.end.bind(span),
      }
    },
    capture: event => ({ eventId: event.eventId, status: "accepted", durable: true, boundary: "local-durable" }),
    checkpoint(event) {
      if (event.name !== "sdk.agent.run") {
        return Promise.resolve({ eventId: event.eventId, status: "accepted", durable: true, boundary: "local-durable" })
      }
      checkpoint = event
      return new Promise(resolve => {
        acknowledge = () => resolve({ eventId: event.eventId, status: "accepted", durable: true, boundary: "local-durable" })
        reached?.()
      })
    },
  })
  try {
    const handle = session.stream("Check the fixture.")
    expect(handle).toMatchObject({ traceId })
    let published = false
    void handle.report.then(() => { published = true })
    await waiting
    expect(checkpoint).toMatchObject({ name: "sdk.agent.run", phase: "end" })
    expect(published).toBe(false)
    acknowledge?.()
    const report = await handle.report
    expect(report.delivery).toMatchObject({
      requiredBoundary: "local-durable", reachedBoundary: "local-durable",
      pendingCritical: 0, rejectedCritical: 0, complete: true,
    })
    await expect(handle.result).resolves.toMatchObject({ text: "Verified.", report })
  } finally {
    acknowledge?.()
    await session.close()
  }
})
