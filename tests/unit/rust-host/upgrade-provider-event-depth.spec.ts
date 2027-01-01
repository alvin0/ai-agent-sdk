import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage, type GenerateOptions } from "@alvin0/ai-agent-sdk-core"
import { anthropicAdapter } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiAdapter } from "@alvin0/ai-agent-sdk-provider-gemini"
import { openAiAdapter } from "@alvin0/ai-agent-sdk-provider-openai"

function depth(n: number) {
  let value: unknown = 1
  for (let i = 0; i < n; i++) value = [value]
  return value
}

const events = {
  chat: [
    { choices: [{ index: 0, delta: { role: "assistant", content: "hi" }, finish_reason: null }] },
    { choices: [{ index: 0, delta: {}, finish_reason: "stop" }] },
  ],
  responses: [
    { type: "response.output_item.added", item: { id: "i", type: "message" } },
    { type: "response.output_text.delta", item_id: "i", delta: "hi" },
    { type: "response.completed", response: {} },
  ],
  anthropic: [
    { type: "message_start", message: {} },
    { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
    { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "hi" } },
    { type: "content_block_stop", index: 0 },
    { type: "message_stop" },
  ],
  gemini: [
    { event_type: "step.start", index: 0, step: { type: "model_output" } },
    { event_type: "step.delta", index: 0, delta: { type: "text", text: "hi" } },
    { event_type: "step.stop", index: 0 },
    { event_type: "interaction.completed", interaction: { status: "completed" } },
  ],
}

async function collect(name: keyof typeof events, rows: object[]) {
  const body = rows.map(row => "data: " + JSON.stringify(row) + "\n\n").join("")
  const fetch = async () => new Response(body, { headers: { "content-type": "text/event-stream" } })
  const options = { fetch, apiKey: "fixture" }
  const provider = name === "chat" || name === "responses" ? "openai" : name
  const adapter = {
    gemini: geminiAdapter(options), anthropic: anthropicAdapter(options),
    chat: openAiAdapter({ ...options, api: "chat-completions" }), responses: openAiAdapter(options),
  }[name]
  const user = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "hello" }] })
  const request = { provider, model: "gpt-6-luna", messages: [user] } as GenerateOptions
  const trace: unknown[] = []
  try {
    for await (const e of adapter.stream(request)) {
      trace.push([e.type, Reflect.get(e, "text") ?? null, Reflect.get(e, "reason")?.kind ?? null])
    }
  } catch (error) {
    trace.push([String(error), error instanceof Error ? Reflect.get(error, "code") : null])
  }
  return { body, trace }
}

async function sample() {
  const extra = depth(200)
  const traces: Record<string, unknown> = {}
  for (const name of ["chat", "responses", "anthropic", "gemini"] as const) {
    traces[name] = await collect(name, events[name].map(row => ({ extra, ...row })))
  }
  const call = { functionCall: { name: "f", args: { a: extra } } }
  traces.unknown = await collect("gemini", [{ candidates: [{ content: { parts: [call] }, finishReason: "STOP" }] }])
  return traces
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("ignores provider extension trees beyond the JSON value depth bound", async () => {
  const expected = readFileSync(join(dirname(parity), "provider_event_depth.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
