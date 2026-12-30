import { cloneAgent, defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { readFileSync } from "node:fs"
import { createServer } from "node:http"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"
import { anthropicPlugin } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiPlugin } from "@alvin0/ai-agent-sdk-provider-gemini"

const id = "gpt-6-luna"
type Frames = { protocol: string; data: string }[]
function options(base: string, protocol: string) {
  return {
    apiKey: "fixture", models: [{ id }], defaultMaxTokens: 500,
    async fetch(_: unknown, init?: RequestInit) {
      const response = await fetch(base + "/" + protocol, init)
      return new Response(response.body, { headers: response.headers })
    },
  }
}

function variants() {
  const original = defineAgent({
    id: "original", name: "Analyst", description: "Brief", provider: "openai", model: id,
    instructions: "Explain.", maxTokens: 1024,
  })
  const copy = cloneAgent(original, {
    id: "a", name: "Reviewer", instructions: "Reply.", maxTokens: 8192,
  })
  return [original, copy].map(({ id, name, description, instructions, provider, model, maxTokens }) =>
    ({ id, name, description, instructions, provider, model, maxTokens }))
}

async function exercise(frames: Frames) {
  const calls: unknown[] = []
  const peer = createServer((request, response) => {
    let input = ""
    request.setEncoding("utf8")
    request.on("data", chunk => { input += chunk })
    request.on("end", () => {
      const protocol = request.url?.slice(1)
      calls.push({ protocol, body: JSON.parse(input) })
      response.writeHead(200, { "content-type": "text/event-stream", connection: "close" })
      response.end(frames.find(row => row.protocol === protocol)?.data)
    })
  })
  await new Promise<void>(resolve => peer.listen(0, "127.0.0.1", resolve))
  const address = peer.address()
  if (!address || typeof address === "string") throw Error("missing address")
  try {
    const base = `http://127.0.0.1:${address.port}`
    return { calls, results: await run(base), definitions: variants() }
  } finally {
    await new Promise<void>(resolve => peer.close(() => resolve()))
  }
}

async function run(base: string) {
  const runtime = await createAgentRuntime({ providers: [
    openAiPlugin(options(base, "responses")),
    anthropicPlugin(options(base, "anthropic")),
    geminiPlugin(options(base, "gemini")),
  ] })
  try {
    const agent = runtime.agent({ id: "a", instructions: "Reply.", model: { provider: "openai", id },
      effort: "high", maxTokens: 8192, compaction: false })
    const session = agent.createSession({ memory: false })
    const results: unknown[] = []
    for (const choice of [{ model: { provider: "openai", id } }, { model: { provider: "anthropic", id } },
      { model: { provider: "gemini", id }, maxTokens: 777 }, { model: { provider: "absent", id } }, {}]) {
      try {
        const answer = await session.run("hello", choice)
        results.push({ text: answer.text, end: answer.endReason.kind })
      } catch (error) {
        if (!(error instanceof Error)) throw error
        results.push({ error: error.message, code: "code" in error ? error.code : null })
      }
    }
    await session.close()
    return results
  } finally {
    await runtime.close()
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const frames: Frames = JSON.parse(readFileSync(join(dirname(parity), "generation.json"), "utf8"))
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "route.json"), "utf8"))
it("switches one call without inheriting generation options or losing history", async () => {
  expect(await exercise(frames)).toEqual(expected)
})
