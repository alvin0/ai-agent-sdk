import { AsyncLocalStorage } from "node:async_hooks"
import { expect, it, onTestFinished } from "vitest"
import { createCoreSpan, createOperationId, type ObservationEvent } from "@alvin0/ai-agent-sdk-core"
import { createObservability, type ObservationExporter } from "@alvin0/ai-agent-sdk-core/observability"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fixture } from "./upgrade-fixture"

const sink = (exporter: ObservationExporter) => ({ exporter, requirement: "best-effort", boundary: "none" } as const)
function entry(sequence: number): ObservationEvent {
  const occurredAt = "2026-12-01T12:00:00.000Z"
  const input = { name: "sdk.model.call", runId: "request", startedAt: occurredAt, monotonicMs: 0 } as const
  return {
    schemaVersion: 1, eventId: createOperationId(), sequence, name: input.name, priority: "critical",
    phase: "start", occurredAt, monotonicMs: sequence,
    resource: { sdkName: "ai-agent-sdk", sdkVersion: "test", runtime: "unknown" },
    correlation: createCoreSpan(input).correlation, data: { status: "queued", count: sequence },
  }
}

it("shares one frozen record between staging and export for session, adapter and tool spans", async () => {
  const staged: ObservationEvent[] = [], exported: ObservationEvent[] = []
  const observation = createObservability({ exporters: [sink({
    id: "watch",
    stage(event) { staged.push(event) },
    async export(packet) {
      exported.push(...packet.events)
      return { batchId: packet.batchId, accepted: true, retryable: false }
    },
  })] })
  onTestFinished(async () => { await observation.shutdown() })
  const session = await fixture({ session: { observation }, replies: [batch(), answer()] })
  await session.run()
  await observation.flush()
  expect(staged.map(event => event.name)).toEqual(expect.arrayContaining([
    "sdk.agent.run", "sdk.model.call", "sdk.tool.call",
  ]))
  expect(exported).toHaveLength(staged.length)
  for (const [i, event] of exported.entries()) {
    expect(event).toBe(staged[i])
    expect(Object.isFrozen(event)).toBe(true)
    expect(Object.isFrozen(event.correlation)).toBe(true)
    expect(Reflect.set(event.data, "status", "changed")).toBe(false)
  }
})

it("keeps the caller context for each flush and defers a protected failure until the next flush", async () => {
  const context = new AsyncLocalStorage<string>()
  const contexts: (string | undefined)[] = [], received: ObservationEvent[] = []
  const bus = createObservability({ exporters: [sink({
    id: "interrupted",
    async export(packet) {
      await Promise.resolve()
      contexts.push(context.getStore())
      received.push(...packet.events)
      if (received.length === 1) throw Error("PRIVATE_EXPORT_FAILURE~%")
      return { batchId: packet.batchId, accepted: true, retryable: false }
    },
  })] })
  onTestFinished(async () => { await bus.shutdown() })
  const input = entry(1)
  bus.capture(input)
  Reflect.set(input.data, "count", 42)
  await context.run("request-a", () => bus.flush())
  await context.run("request-b", () => bus.flush())
  expect(contexts).toEqual(["request-a", "request-b"])
  expect(received.map(e => e.name)).toEqual(["sdk.model.call", "sdk.observer.failure"])
  expect(received[1]?.data.observerId).toBe("exporter:interrupted")
  expect(received[0]?.data.count).toBe(1)
  expect(JSON.stringify(bus.health())).not.toContain("PRIVATE_EXPORT_FAILURE~%")
})

it("finishes the outer admission after an exporter id getter captures another event", async () => {
  const seen: number[] = []
  let nested: (() => void) | undefined
  const bus = createObservability({ maxQueueEvents: 1, exporters: [sink({
    get id() {
      const run = nested
      nested = undefined
      run?.()
      return "reader"
    },
    async export(packet) {
      seen.push(...packet.events.map(event => event.sequence))
      return { batchId: packet.batchId, accepted: true, retryable: false }
    },
  })] })
  onTestFinished(async () => { await bus.shutdown() })
  nested = () => { bus.capture(entry(2)) }
  expect(bus.capture(entry(1)).status).toBe("accepted")
  await bus.flush()
  expect(seen).toEqual([2, 1])
})

it("contains a rejected transform once per bus and sanitizes its next replacement", async () => {
  const events: ObservationEvent[] = []
  const bus = createObservability({
    processors: [{ id: "edit", transform(event) {
      if (event.sequence === 1) throw Error("PRIVATE_TRANSFORM~%")
      if (event.sequence === 2) return undefined
      return { ...event, data: { status: "done", authorization: "PRIVATE_REPLACEMENT~%" } }
    } }],
    exporters: [sink({ id: "safe", async export(packet) {
      events.push(...packet.events)
      return { batchId: packet.batchId, accepted: true, retryable: false }
    } })],
  })
  onTestFinished(async () => { await bus.shutdown() })
  expect([1, 2, 3].map(i => bus.capture(entry(i)).status)).toEqual(["rejected", "rejected", "accepted"])
  await bus.flush()
  expect(events.map(e => e.name)).toEqual(["sdk.observer.failure", "sdk.model.call"])
  expect(events.at(-1)?.data.status).toBe("done")
  expect(bus.health().processorFailures).toBe(2)
  expect(JSON.stringify(events)).not.toContain("PRIVATE_TRANSFORM~%")
  expect(JSON.stringify(events)).not.toContain("PRIVATE_REPLACEMENT~%")
})

it("reuses the staged record when a required exporter retries", async () => {
  const received: ObservationEvent[] = []
  const bus = createObservability({ mode: "reliable", exporters: [{
    requirement: "required", boundary: "local-durable", exporter: {
      id: "retry", supportedBoundaries: ["local-durable"],
      stage(event) { received.push(event) },
      async export(packet) {
        received.push(...packet.events)
        return { batchId: packet.batchId, accepted: received.length > 2, retryable: true }
      },
    },
  }] })
  onTestFinished(async () => { await bus.shutdown() })
  const input = entry(1)
  bus.capture(input)
  await bus.flush()
  await bus.flush()
  const versions = received.filter(event => event.eventId === input.eventId)
  expect(versions).toHaveLength(3)
  expect(versions[0]).toBe(versions[1])
  expect(versions[0]).toBe(versions[2])
})

it("uses a capture method installed while the same run is publishing", async () => {
  const observation = createObservability()
  onTestFinished(async () => { await observation.shutdown() })
  const seen: string[] = []
  const capture = observation.capture.bind(observation)
  const session = await fixture({ session: { observation }, event() {
    observation.capture = event => {
      seen.push(event.name)
      return capture(event)
    }
  } })
  await session.run()
  expect(seen).toEqual(expect.arrayContaining(["sdk.model.call", "sdk.agent.turn", "sdk.agent.run"]))
})

it.each([
  ["PreToolUse", "t", 0],
  ["PermissionRequest", "t", 0],
  ["PostToolUse", "t", 2],
  ["PreToolUse", "other", 2],
] as const)("classifies calls according to %s matching %s", async (hook, matcher, expected) => {
  let checked = 0
  const tool = defineTool({
    name: "t", description: "test", parameters: { type: "object" },
    isConcurrencySafe() { checked++; return true },
    async execute() { return 1 },
  })
  const session = await fixture({
    def: { tools: [tool] }, replies: [batch(call("a"), call("b"))],
    session: { lifecycleHooks: { [hook]: [{ matcher, handler() {} }] } },
  })
  await session.run()
  expect(checked).toBe(expected)
})
