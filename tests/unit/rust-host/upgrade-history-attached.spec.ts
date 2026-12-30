import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  createMessage, createUserMessage, defineAgent, ModelRegistry, ToolCallId, type Message, type ModelAdapter,
} from "@alvin0/ai-agent-sdk-core"
import { History, normalizeToolPairing } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"

const a = ToolCallId("a")
const b = ToolCallId("b")

function result(callId: typeof a) {
  const content = [{ type: "text" as const, text: "found" }]
  return createMessage({ role: "user", source: { kind: "tool", name: "lookup", callId },
    content: [{ type: "tool-result", toolCallId: callId, content }] })
}

function journal() {
  const history = new History()
  history.append({ kind: "user", message: createUserMessage({ source: { kind: "user" },
    content: [{ type: "text", text: "remember" }] }) })
  const content = [a, b].map(id => ({ type: "tool-call" as const, id, name: "lookup", arguments: "{}" }))
  history.append({ kind: "assistant", message: createMessage({
    role: "assistant", source: { kind: "model", provider: "p", model: "gpt-6-luna" }, content,
  }) })
  for (const callId of [a, b]) history.append({ kind: "tool-call", callId, name: "lookup", rawArguments: "{}" })
  history.append({ kind: "tool-result", callId: b, message: result(b),
    result: { isError: false, value: "found", content: [{ type: "text", text: "found" }] } })
  return history
}

function describe(messages: readonly Message[]) {
  return messages.map(m => [m.role, m.content])
}

async function exercise() {
  const history = journal()
  const raw = describe(history.messages())
  const corrected = describe(normalizeToolPairing([result(a), ...history.messages()]))
  const script = new Script([])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], script)
  const agent = defineAgent({ id: "a", instructions: "x", provider: "p", model: "gpt-6-luna", compaction: false })
  const session = agent.createSession({ registry, history })
  try {
    const reply = await session.run("next")
    const entries = history.entries().map(entry => [entry.seq, entry.event.kind])
    return { raw, corrected, text: reply.text, requests: script.requests.map(r => describe(r.messages)),
      entries, visible: describe(history.messages()) }
  } finally { await session.close() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "attached.json"), "utf8"))

it("attaches a caller history and pairs unresolved calls only for the model", async () => {
  expect(await exercise()).toEqual(expected)
})
it("forwards the same session ID to the provider across runs and restore", async () => {
  const ids: unknown[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new class extends Script {
    override async *stream(options: Parameters<ModelAdapter["stream"]>[0],
      context?: Parameters<ModelAdapter["stream"]>[1]) {
      ids.push(context?.correlation?.sessionId)
      yield* super.stream(options)
    }
  }([]))
  const agent = defineAgent({ id: "a", instructions: "test", model: "gpt-6-luna", provider: "p" })
  const session = agent.createSession({ registry })
  try {
    await session.run("first")
    await session.run("second")
    const resumed = agent.resumeSession({ registry, snapshot: session.snapshot() })
    try { await resumed.run("third") } finally { await resumed.close() }
    expect(ids).toEqual(Array(3).fill(session.conversationId))
  } finally { await session.close() }
})
