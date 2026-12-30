import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, ToolCallId } from "@alvin0/ai-agent-sdk-core"
import { Script, tool } from "./upgrade-fixture"

async function attempt(aligned: boolean) {
  const response = { protocol: "antigravity" }
  const blocks = [{ thoughtSignature: "one" }, { thoughtSignature: "two" }]
  const replayState = { response, blocks: aligned ? blocks : blocks.slice(0, 1) }
  const script = new Script([[
    { type: "block-start", index: 3, blockType: "reasoning" },
    { type: "reasoning-delta", index: 3, text: "check", kind: "content" },
    { type: "block-end", index: 3, block: { type: "reasoning", text: "check", kind: "content",
      providerState: { thoughtSignature: "one" } } },
    { type: "block-end", index: 1,
      block: { type: "tool-call", id: ToolCallId("ask"), name: "t", arguments: "{}" } },
    { type: "finish", reason: { kind: "tool-calls" }, replayState },
  ]])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], script)
  const agent = defineAgent({ id: "a", instructions: "test", model: "gpt-6-luna", provider: "p", tools: [tool()] })
  const session = agent.createSession({ registry })
  try {
    const events: unknown[] = []
    const stream = session.stream("lookup")
    for await (const event of stream) {
      if (event.type === "reasoning-delta" || event.type === "assistant-reasoning") {
        events.push([event.type, event.text, event.reasoningKind])
      }
    }
    await stream.result
    const restored = agent.resumeSession({ snapshot: session.snapshot(), registry })
    try { await restored.run("again") } finally { await restored.close() }
    const requests = script.requests.slice(1).map(request => {
      const message = request.messages.find(m => m.role === "assistant")
      if (message?.source.kind !== "model") throw new Error("No assistant message")
      return { replay: message.source.replayState ?? null, blocks: message.content }
    })
    return { events, requests }
  } finally { await session.close() }
}

async function exercise() {
  return [await attempt(true), await attempt(false)]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "reasoning.json"), "utf8"))

it("replays aligned thought signatures and drops a misaligned envelope", async () => {
  expect(await exercise()).toEqual(expected)
})
