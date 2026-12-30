import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"
import { tool } from "./upgrade-fixture"

function data(deltas: object[], reason: string) {
  const rows = [...deltas, {}].map((delta, i) => ({
    choices: [{ index: 0, delta, finish_reason: i === deltas.length ? reason : null }],
  }))
  return rows.map(row => `data: ${JSON.stringify(row)}\r\n\r\n`).join("") + "data: [DONE]\r\n\r\n"
}

async function exercise() {
  const call = { index: 0, type: "function", id: "ask", function: { name: "t", arguments: "{}" } }
  const first = data([{ reasoning_content: "Checking." }, { tool_calls: [call] }], "tool_calls")
  const done = data([{ content: "OK" }], "stop")
  const inputs: unknown[] = []
  const model = openAiPlugin({ api: "chat-completions", apiKey: "fixture", async fetch(_, init) {
    const body = JSON.parse(String(init?.body)) as { messages: { role: string }[] }
    inputs.push(body.messages.filter(m => m.role === "assistant"))
    return new Response(inputs.length === 1 ? first : done, { headers: { "content-type": "text/event-stream" } })
  } })
  const runtime = await createAgentRuntime({ providers: [model] })
  const agent = runtime.agent({ id: "a", instructions: "Check", model: { provider: "openai", id: "gpt-6-luna" },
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
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "chat-replay.json"), "utf8"))

it("replays chat reasoning on the next request and after a snapshot", async () => {
  expect(await exercise()).toEqual(expected)
})
