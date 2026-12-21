import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, createCoreSpan, type ObservationEvent, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool, type ApprovalDecision, type ApprovalRequest } from "@alvin0/ai-agent-sdk-core/agent"

it.each([
  { answer: "allow", observed: false }, { answer: "deny", observed: false },
  { answer: "allow", observed: true }, { answer: "deny", observed: true },
] as const)("publishes pending $answer with observation=$observed", async ({ answer, observed }) => {
  const observations: ObservationEvent[] = []
  const registry = new ModelRegistry()
  let requests = 0
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      expect(options.tools?.map(tool => tool.name)).toEqual(["verify"])
      if (++requests === 1) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("fixture-call"), name: "verify", arguments: '{"name":"record"}',
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  let requested: ApprovalRequest | undefined
  let resolve: ((answer: ApprovalDecision) => void) | undefined
  let calls = 0
  const tool = defineTool({
    name: "verify", description: "Verify a record.", parameters: { type: "object" },
    execute: () => { calls++; return "Checked" },
  })
  const session = defineAgent({
    id: "approval-effects", provider: "offline", model: "gpt-6-luna", mode: "basic",
    compaction: false, instructions: "Check the fixture.",
  }).createSession({
    registry, tools: [tool],
    ...(observed ? { observation: {
      mode: "operational" as const,
      openSpan: createCoreSpan,
      capture(event: ObservationEvent) {
        observations.push(event)
        return { eventId: event.eventId, status: "accepted" as const, durable: false, boundary: "none" as const }
      },
    } } : {}),
    approvals: {
      request(request) {
        expect(requested).toBeUndefined()
        requested = request
        return new Promise<ApprovalDecision>(finish => { resolve = finish })
      },
    },
    interceptors: [{ name: "approve", async before() { return { kind: "ask", reason: "Check permission." } } }],
  })
  try {
    const stream = session.stream("Verify the record.")
    const events: string[] = []
    for await (const event of stream) {
      events.push(event.type)
      if (event.type === "approval-request") {
        expect(calls).toBe(0)
        expect(event.request).toEqual(requested)
        expect(event.request).toMatchObject({
          callId: "fixture-call", runId: stream.runId, conversationId: session.conversationId,
          args: { name: "record" }, reason: "Check permission.",
        })
        expect(event.request.approvalRequestId).not.toBe(event.request.callId)
        resolve?.(answer)
      }
    }
    expect((await stream.result).text).toBe("Checked.")
    expect(events.filter(event => event === "approval-request")).toEqual(["approval-request"])
    expect(calls).toBe(answer === "allow" ? 1 : 0)
    const inputOperations = observations.filter(event => event.name === "sdk.user.input.wait")
    expect(inputOperations.map(event => event.phase)).toEqual(observed ? ["start", "end"] : [])
    for (const operation of inputOperations) {
      expect(operation.correlation).toMatchObject({ runId: stream.runId, toolCallId: "fixture-call" })
    }
  } finally {
    resolve?.("abort")
    await session.close()
  }
})
