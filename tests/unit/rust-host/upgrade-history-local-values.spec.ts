import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  createMessage, createUserMessage, defineAgent, ModelRegistry, ToolCallId,
} from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"

function local(value: unknown) {
  const history = new History()
  const id = ToolCallId("a")
  history.append({ kind: "user", message: createUserMessage({ source: { kind: "user" },
    content: [{ type: "text", text: "remember" }] }) })
  const content = [{ type: "tool-call" as const, id, name: "lookup", arguments: "{}" }]
  const message = createMessage({ role: "assistant", source: { kind: "model", provider: "p", model: "m" }, content })
  const assistant = { kind: "assistant" as const, message }
  Reflect.set(assistant, "usage", undefined)
  history.append(assistant)
  history.append({ kind: "tool-call", callId: id, name: "lookup", rawArguments: "{}" })
  const blocks = [{ type: "text" as const, text: "found" }]
  const result = createMessage({ role: "user", source: { kind: "tool", name: "lookup", callId: id },
    content: [{ type: "tool-result", toolCallId: id, content: blocks }] })
  const event = { kind: "tool-result" as const, callId: id, message: result,
    result: { isError: false as const, value: null, content: blocks }, name: "lookup" }
  Reflect.set(event.result, "value", value)
  history.append(event)
  return history
}

function detail(row: object) {
  const result: unknown = Reflect.get(row, "result")
  const value: unknown = result && typeof result === "object" ? Reflect.get(result, "value") : undefined
  if (value instanceof Map) return [...value.entries()]
  if (value instanceof Date) return value.toISOString()
  return typeof value === "bigint" ? String(value) : typeof value
}

function view(history: History) {
  return history.entries().map(({ event }) => [event.kind, Object.hasOwn(event, "usage"),
    Reflect.get(event, "name") ?? null, detail(event)])
}

async function attempt(value: unknown) {
  try {
    const history = local(value)
    const before = view(history)
    const model = new Script([])
    const registry = new ModelRegistry()
    registry.registerAdapter(["p"], model)
    const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "x", compaction: false })
    const session = agent.createSession({ registry, history })
    try {
      const reply = await session.run("answer")
      return { text: reply.text, before, after: view(history),
        requests: model.requests.map(r => r.messages.map(m => m.content)) }
    } finally { await session.close() }
  } catch (error) { return String(error) }
}

async function sample() {
  return { optional: await attempt(undefined), date: await attempt(new Date(0)),
    map: await attempt(new Map([["color", "green"]])), count: await attempt(42n) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("keeps structured clone data in the attached History while projecting model content", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "history_local_values.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
