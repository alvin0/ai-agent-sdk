import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createMessage, createUserMessage, type GenerateOptions } from "@alvin0/ai-agent-sdk-core"
import { anthropicAdapter } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { call } from "./upgrade-fixture"

const model = "gpt-6-luna"
const provider = "anthropic"

function args(depth: number) {
  return '{"key":' + "[".repeat(depth) + '{"input":"value","ok":true}' + "]".repeat(depth) + "}"
}

function history(raw: string) {
  const source = { kind: "model", model, provider }
  return [
    createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: raw }] }),
    createMessage({ role: "assistant", source, content: [call("a", "f", raw)] } as never),
    createMessage({ role: "assistant", source, content: [call("b", "f", '{"same":"value"}')] } as never),
    createMessage({ role: "tool", source: { kind: "tool", name: "f", callId: "a" },
      content: ["a", "b"].map(callId => ({ type: "tool-result", callId, name: "f",
        content: [{ type: "text", text: "ok" }], isError: false })) } as never),
  ]
}

async function replay(raw: string) {
  let frame: { messages: { content: { type: string; input?: unknown; text?: string }[] }[] } | undefined
  const adapter = anthropicAdapter({ apiKey: "fixture", models: [{ id: model }], async fetch(_, init) {
    frame = JSON.parse(String(init?.body))
    const tape = [
      { type: "message_start", message: { id: "m", usage: { input_tokens: 1, output_tokens: 0 } } },
      { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
      { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "ok" } },
      { type: "content_block_stop", index: 0 },
      { type: "message_delta", delta: { stop_reason: "end_turn" }, usage: { output_tokens: 1 } },
      { type: "message_stop" },
    ]
    return new Response(tape.map(row => "data: " + JSON.stringify(row) + "\n\n").join(""),
      { headers: { "content-type": "text/event-stream" } })
  } })
  const ready = await adapter.prepareCall(provider, model)
  const request = { provider, model, system: "test", messages: history(raw) } as GenerateOptions
  for await (const row of ready.stream(request)) {
    if (row.type === "finish") break
  }
  if (!frame) throw new Error("no replay")
  const blocks = frame.messages.flatMap(message => message.content)
  const inputs = blocks.filter(block => block.type === "tool_use").map(block => JSON.stringify(block.input))
  return { raw, inputs, user: blocks[0]?.text === raw }
}

async function sample() {
  const broken = args(200).slice(0, -1)
  return Promise.all([args(2), args(200), args(512), broken].map(replay))
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("keeps nested tool input on replay without replacing matching text or another call", async () => {
  const expected = readFileSync(join(dirname(parity), "anthropic_replay.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
