import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, type AgentSession } from "@alvin0/ai-agent-sdk-core/agent"


it("commits a pending task after the round that could not see it", async () => {
  let session!: AgentSession
  let requests: readonly GenerateOptions["messages"][] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests = [...requests, options.messages]
      if (requests.length === 1) {
        session.inject("Queued input")
        expect(session.hasUnansweredInput()).toBe(true)
        expect(session.history.messages()).toHaveLength(1)
        expect(session.snapshot().history.entries).toHaveLength(2)
      }
      yield { type: "text-delta", index: 0, text: `Answer ${requests.length}` }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  session = defineAgent({
    id: "pending-input", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Answer the work request.", compaction: false,
  }).createSession({ registry })
  try {
    expect(session.inject("First input")).toBe(1)
    expect(session.hasUnansweredInput()).toBe(true)
    const outcome = await session.runPending()
    expect(outcome.text).toBe("Answer 2")
    expect(requests).toHaveLength(2)
    expect(requests[1]?.at(-1)?.content).toEqual([{ type: "text", text: "Queued input" }])
    const messages = session.history.messages()
    expect(messages.map(message => message.content[0]?.type === "text" && message.content[0].text)).toEqual([
      "First input", "Answer 1", "Queued input", "Answer 2",
    ])
    expect(session.hasUnansweredInput()).toBe(false)
  } finally {
    await session.close()
  }
})

it("scopes an invocation model override to its own history and report", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline", "alternate"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: `${options.provider}/${options.model}` }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "model-override", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Answer the work request.", compaction: false,
  }).createSession({ registry })
  try {
    const alternate = await session.run("Override", { model: { provider: "alternate", model: "gpt-6-luna" } })
    const normal = await session.run("Default")
    expect(alternate.report.modelCalls[0]).toMatchObject({ provider: "alternate", model: "gpt-6-luna" })
    expect(alternate.message?.source).toMatchObject({ kind: "model", provider: "alternate" })
    expect(normal.report.modelCalls[0]).toMatchObject({ provider: "offline", model: "gpt-6-luna" })
    expect(normal.message?.source).toMatchObject({ kind: "model", provider: "offline" })
  } finally {
    await session.close()
  }
})

it("times out each invocation callback and still offers every later event", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Complete." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "observer-timeout", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Answer the work request.", compaction: false,
  }).createSession({ registry, runtimeLimits: { observerTimeoutMs: 10 } })
  const observed: string[] = []
  try {
    const response = await session.run("Report.", {
      onEvent(event) {
        observed.push(event.type)
        return new Promise<void>(() => {})
      },
    })
    expect(response.text).toBe("Complete.")
    expect(observed).toEqual([
      "agent-start", "span-start", "turn-start", "span-start", "step-start", "text-delta", "text-end",
      "span-end", "step-end", "assistant-message", "assistant-text", "span-end", "turn-end", "agent-end",
    ])
  } finally {
    await session.close()
  }
})

it("retains history and memory when a later run needs the compatibility engine", async () => {
  const requests: string[][] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(options.messages.flatMap(message =>
        message.content.flatMap(block => block.type === "text" ? [block.text] : [])))
      yield { type: "text-delta", index: 0, text: `Answer ${requests.length}` }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "session-handoff", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Answer the work request.", compaction: false,
  }).createSession({ registry })
  try {
    await session.run("First input")
    const snapshot = session.snapshot()
    const compatibility = await session.run("Second input", { validateOutput() {} })
    expect(compatibility.text).toBe("Answer 2")
    expect(requests[1]?.slice(-3)).toEqual(["First input", "Answer 1", "Second input"])
    expect(session.snapshot().history.entries.slice(0, 2)).toEqual(snapshot.history.entries)
    expect(session.snapshot().memory).toEqual(snapshot.memory)
  } finally {
    await session.close()
  }
})
