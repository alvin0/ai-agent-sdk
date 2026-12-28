import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "../../../packages/core/src/index.ts"
import { AgentSession, defineAgent, defineTool, type AgentRunEvent } from "../../../packages/core/src/agent/index.ts"

// A consumer that reacts at once to an event counts before the run goes on: it can add input, or stop the run.
// These rules come from the TypeScript implementation, and this file passes on its sources too.
type Act = "inject" | "abort" | "break"
type Way = "run" | "stream"
interface Scene { at: AgentRunEvent["type"]; nth?: number; act: Act; slow?: boolean }

const pause = (ms: number) => new Promise(resolve => setTimeout(resolve, ms))

async function react(way: Way, { at, nth = 1, act, slow = false }: Scene) {
  const log: string[] = []
  const events: string[] = []
  class Model extends ModelAdapter {
    override async *stream({ messages }: GenerateOptions): AsyncGenerator<StreamChunk> {
      const start = messages.findLastIndex(message => message.role === "assistant") + 1
      const input = messages.slice(start).flatMap(message => typeof message.content === "string" ? [message.content]
        : message.content.map(block => block.type === "text" ? block.text : block.type))
      log.push("model: " + input.filter(text => !text.startsWith("<task-memory>")).join(" | "))
      await pause(1)
      if (log.length === 1) {
        yield { type: "block-end", index: 0,
          block: { type: "tool-call", id: ToolCallId("call"), name: "look", arguments: "{}" } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
        return
      }
      yield { type: "text-delta", index: 0, text: "answer" }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new Model())
  const look = defineTool({ name: "look", description: "Look.", parameters: { type: "object", properties: {} },
    async execute() { log.push("tool"); await pause(1); return "seen" } })
  const session = new AgentSession(defineAgent({ id: "agent", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Answer.", compaction: false, tools: [look] }), { registry })
  const controller = new AbortController()
  let seen = 0
  const reacts = ({ type }: AgentRunEvent) => {
    events.push(type)
    if (type !== at || ++seen !== nth) return false
    if (act === "inject") session.inject("More.")
    if (act === "abort") controller.abort(new Error("enough"))
    return true
  }
  const options = { signal: controller.signal }
  const drive = async () => {
    const run = session.stream("Go.", options)
    const result = run.result.then(({ text }) => text, (error: unknown) => (error as Error).message)
    const consume = async () => {
      for await (const event of run) {
        const reacted = reacts(event)
        if (reacted && act === "break") break
        if (reacted && slow) await pause(20)
      }
    }
    // The stream of a stopped run ends with the error of its result.
    await consume().catch(() => undefined)
    return result
  }
  const result = way === "stream" ? await drive()
    : await session.run("Go.", { ...options, onEvent(event) { reacts(event) } })
      .then(({ text }) => text, (error: unknown) => (error as Error).message)
  return { log, result, events: events.filter(type => !type.startsWith("span")) }
}

const ways = ["run", "stream"] as const
const inBothWays = <T extends readonly unknown[]>(rows: readonly T[]) =>
  ways.flatMap(way => rows.map(row => [way, ...row] as const))

it.each(inBothWays<[AgentRunEvent["type"], number, readonly string[]]>([
  ["agent-start", 1, ["model: Go. | More.", "tool", "model: tool-result"]],
  ["turn-start", 1, ["model: Go.", "tool", "model: tool-result | More."]],
  ["assistant-message", 1, ["model: Go.", "tool", "model: tool-result | More."]],
  ["tool-result", 1, ["model: Go.", "tool", "model: tool-result | More."]],
  ["step-end", 1, ["model: Go.", "tool", "model: tool-result", "model: More."]],
  ["assistant-message", 2, ["model: Go.", "tool", "model: tool-result", "model: More."]],
  ["step-end", 2, ["model: Go.", "tool", "model: tool-result", "model: More."]],
]))("adds input from the consumer of a %s at %s %i", async (way, at, nth, expected) => {
  const { log, result } = await react(way, { at, nth, act: "inject" })
  expect(log).toEqual(expected)
  expect(result).toBe("answer")
})

it.each(inBothWays<[AgentRunEvent["type"], number, readonly string[]]>([
  ["agent-start", 1, []],
  ["turn-start", 1, []],
  ["assistant-message", 1, ["model: Go."]],
  ["tool-result", 1, ["model: Go.", "tool"]],
  ["step-end", 1, ["model: Go.", "tool"]],
  ["assistant-message", 2, ["model: Go.", "tool", "model: tool-result"]],
  ["turn-end", 1, ["model: Go.", "tool", "model: tool-result"]],
  ["agent-end", 1, ["model: Go.", "tool", "model: tool-result"]],
]))("stops a %s when its consumer aborts at %s %i", async (way, at, nth, expected) => {
  const { log, result, events } = await react(way, { at, nth, act: "abort" })
  expect(log).toEqual(expected)
  expect(result).toBe("enough")
  expect(events.at(-1)).toBe("agent-end")
})

it("runs no tool when the consumer leaves the stream before it", async () => {
  const { log, result } = await react("stream", { at: "assistant-message", act: "break" })
  await pause(10)
  expect(log).toEqual(["model: Go."])
  expect(result).toBe("agent event consumer stopped")
})

it("does not wait for a slow consumer", async () => {
  const { log } = await react("stream", { at: "assistant-message", act: "inject", slow: true })
  expect(log).toEqual(["model: Go.", "tool", "model: tool-result | More."])
})
