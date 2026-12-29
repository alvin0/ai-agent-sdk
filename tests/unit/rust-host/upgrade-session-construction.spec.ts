import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentMemory, History, ToolRegistry, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

const base = { id: "guide", instructions: "Answer.", provider: "fixture", model: "gpt-6-luna" }
const registry = new ModelRegistry()

it("reports a required broker before a bad limit, then a bad limit before the conversation id", () => {
  const invalid = { registry, runtimeLimits: { maxTotalTokens: 0 }, conversationId: " " }
  const guided = defineAgent({ ...base, mode: "deep-human-in-loop" })
  expect(() => guided.createSession(invalid))
    .toThrow(new TypeError("agent 'guide' requires a userInput broker in deep-human-in-loop mode"))
  const agent = defineAgent(base)
  expect(() => agent.createSession(invalid))
    .toThrow(new RangeError("agent runtimeLimits.maxTotalTokens must be a positive safe integer or 'auto'"))
  expect(() => agent.createSession({ registry, conversationId: "🗺".repeat(129) }))
    .toThrow(new TypeError("agent conversationId must be a non-empty string of at most 256 characters"))
})

it("keeps resources by identity and counts units of the original conversation id", async () => {
  const history = new History(), memory = new AgentMemory()
  const conversationId = "🗺".repeat(127) + "\udc12!"
  const reads: string[] = []
  const agent = defineAgent(base)
  const session = agent.createSession({
    history, memory, conversationId,
    get registry() { reads.push("registry"); return registry },
    get runtimeLimits() {
      reads.push("limits")
      return { get maxTotalTokens() { reads.push("tokens"); return 42 } }
    },
  })
  try {
    expect(session.definition).toBe(agent)
    expect(session.conversationId).toBe(conversationId)
    expect(session.history).toBe(history)
    expect(session.memory).toBe(memory)
    expect(Object.isFrozen(session.options)).toBe(true)
    expect(Object.isFrozen(session.runtimeLimits)).toBe(true)
    expect(session.runtimeLimits.maxTotalTokens).toBe(42)
    expect(reads).toEqual(["registry", "limits", "tokens"])
  } finally { await session.close() }
})

it("queries the caller's catalog in order and stops on its first thrown value", () => {
  const calls: string[] = []
  const failure = new Error("read failed")
  const tools = new ToolRegistry()
  const tool = defineTool({ name: "first", description: "first", parameters: { type: "object" },
    execute: async () => "ok" })
  tools.names = function () {
    expect(this).toBe(tools)
    calls.push("names")
    return ["first", "absent", "fail", "last"]
  }
  tools.get = function (name) {
    expect(this).toBe(tools)
    calls.push(name)
    if (name === "fail") throw failure
    return name === "first" ? tool : undefined
  }
  let error: unknown
  try { defineAgent(base).createSession({ registry, tools }) } catch (thrown) { error = thrown }
  expect(error).toBe(failure)
  expect(calls).toEqual(["names", "first", "absent", "fail"])
})
