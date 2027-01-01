import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import {
  antigravityAdapter, memoryAntigravityCredentialStore,
} from "@alvin0/ai-agent-sdk-provider-antigravity"

async function sample() {
  const login = {
    version: 1 as const, projectId: "fixture", clientId: "offline", obtainedAt: "2026-11-02T00:00:00.000Z",
    tokens: { access_token: "fixture", refresh_token: "offline", expires_at: 2200000000000 },
  }
  const input = '{"n":1.0,"2":true,"1":true,"nested":{"y":1.0e-6,"3":4.0,"a":-0}}'
  const event = { response: {
    candidates: [{ content: { parts: [{ functionCall: { name: "f", args: "ARGS" } }] }, finishReason: "STOP" }],
    usageMetadata: { promptTokenCount: 3, candidatesTokenCount: 2, totalTokenCount: 5 },
  } }
  const data = "data: " + JSON.stringify(event).replace('"ARGS"', input) + "\n\n"
  const model = antigravityAdapter({
    authStore: memoryAntigravityCredentialStore(login), models: [{ id: "m", name: "M" }],
    async fetch() { return new Response(data, { headers: { "content-type": "text/event-stream" } }) },
  })
  const call = await model.prepareCall("antigravity", "m")
  const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "hi" }] })
  const texts = []
  for await (const e of call.stream({ provider: "antigravity", model: "m", system: "x", messages: [message] })) {
    if (e.type === "tool-call-delta") texts.push(e.argumentsDelta)
    if (e.type === "block-end" && e.block.type === "tool-call") texts.push(e.block.arguments)
  }
  return { data, texts }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("normalizes Antigravity argument numbers and keys in deltas and completed blocks", async () => {
  const expected = readFileSync(join(dirname(parity), "antigravity_arguments.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
