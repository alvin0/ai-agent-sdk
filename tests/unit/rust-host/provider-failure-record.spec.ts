import { describe, expect, it } from "vitest"
import { ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { openAiAdapter } from "@alvin0/ai-agent-sdk-provider-openai"

const frames = [
  '{"type":"response.created","response":{"id":"r1"}}',
  '{"type":"response.output_item.added","item":{"id":"i1","type":"message"}}',
  '{"type":"response.output_text.delta","item_id":"i1","delta":"hi"}',
]

// The connection breaks after the first text.
function broken(): Response {
  const encoder = new TextEncoder()
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const frame of frames) controller.enqueue(encoder.encode(`data: ${frame}\n\n`))
      setTimeout(() => {
        controller.error(Object.assign(new Error("private socket text"), { code: "ECONNRESET" }))
      }, 5)
    },
  })
  return new Response(body, { status: 200, headers: { "content-type": "text/event-stream" } })
}

function run(fetch: () => Promise<Response>) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["openai"], openAiAdapter({
    apiKey: "offline", baseUrl: "https://offline.invalid/v1", fetch,
  }))
  return defineAgent({
    id: "network", provider: "openai", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
  }).createSession({ registry }).run("Go.")
}

describe("a provider request that fails", () => {
  it("names the request when its connection breaks", async () => {
    const { outcome, report } = await run(() => Promise.resolve(broken()))
    expect(outcome.reason).toMatchObject({
      kind: "error",
      failure: { code: "TRANSPORT", message: "OpenAI request to https://offline.invalid failed" },
    })
    expect(report?.modelCalls[0]).toMatchObject({ status: "error", error: { code: "TRANSPORT" } })
    expect(JSON.stringify(report)).not.toMatch(/private|providerFailure/)
  })

  it("keeps the HTTP status in the report", async () => {
    const { outcome, report } = await run(() => Promise.resolve(new Response("{}", { status: 401 })))
    expect(outcome.reason).toMatchObject({ kind: "error", failure: { status: 401 } })
    expect(report?.modelCalls[0]).toMatchObject({ status: "error", error: { status: 401 } })
    expect(report?.errors).toContainEqual(expect.objectContaining({ stage: "model-call", status: 401 }))
  })
})
