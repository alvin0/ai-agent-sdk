import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { geminiPlugin } from "@alvin0/ai-agent-sdk-provider-gemini"
import { tool } from "./upgrade-fixture"

function sse(...events: { event_type: string, [key: string]: unknown }[]) {
  return events.map(e => `event: ${e.event_type}\r\ndata: ${JSON.stringify(e)}\r\n\r\n`).join("")
}

const first = sse(
  { event_type: "step.start", index: 0, step: { type: "thought" } },
  { event_type: "step.delta", index: 0, delta: { type: "thought_signature", signature: "signed-🦋" } },
  { event_type: "step.delta", index: 0,
    delta: { type: "thought_summary", content: { type: "text", text: "Checking." } } },
  { event_type: "step.stop", index: 0 },
  { event_type: "step.start", index: 1, step: { type: "function_call", name: "t", id: "ask", arguments: {} } },
  { event_type: "step.stop", index: 1 },
  { event_type: "interaction.completed", interaction: { status: "requires_action" } },
)

const done = sse(
  { event_type: "step.start", index: 0, step: { type: "model_output" } },
  { event_type: "step.delta", index: 0, delta: { type: "text", text: "OK" } },
  { event_type: "step.stop", index: 0 },
  { event_type: "interaction.completed", interaction: { status: "completed" } },
)

async function exercise() {
  const inputs: unknown[] = []
  const model = geminiPlugin({ apiKey: "fixture", async fetch(_, init) {
    const body = JSON.parse(String(init?.body)) as { input: unknown }
    inputs.push(body.input)
    return new Response(inputs.length === 1 ? first : done, { headers: { "content-type": "text/event-stream" } })
  } })
  const runtime = await createAgentRuntime({ providers: [model] })
  const agent = runtime.agent({ id: "a", instructions: "Check", model: { provider: "gemini", id: "gpt-6-luna" },
    tools: [tool()] })
  const session = agent.createSession()
  try {
    const reply = await session.run("lookup")
    const saved = session.snapshot()
    const restored = agent.resumeSession(JSON.parse(JSON.stringify(saved)) as typeof saved)
    try {
      await restored.run("again")
      return { first, done, inputs, text: reply.text }
    } finally { await restored.close() }
  } finally {
    await session.close()
    await runtime.close()
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "replay.json"), "utf8"))

it("replays Gemini signatures through a tool call and a restored session", async () => {
  expect(await exercise()).toEqual(expected)
})

