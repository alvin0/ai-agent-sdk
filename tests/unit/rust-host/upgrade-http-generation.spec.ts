import { readFileSync } from "node:fs"
import { createServer } from "node:http"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"
import { anthropicPlugin } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiPlugin } from "@alvin0/ai-agent-sdk-provider-gemini"
import { copilotPlugin, memoryCopilotCredentialStore } from "@alvin0/ai-agent-sdk-provider-copilot"

type Protocol = "responses" | "chat" | "anthropic" | "gemini" | "copilot"
interface Row {
  protocol: Protocol
  data: string
  overrides: (number | null)[]
  expected?: unknown
}

function providerPlugin(protocol: Protocol, url: string) {
  const options = {
    apiKey: "fixture",
    async fetch(input: unknown, init?: RequestInit) {
      if (String(input).endsWith("/token")) return Response.json({ token: "fixture", expires_at: 2_200_000_000 })
      const response = await fetch(url, init)
      return new Response(response.body, { headers: response.headers })
    },
  }
  return {
    responses: () => openAiPlugin(options),
    chat: () => openAiPlugin({ ...options, api: "chat-completions" }),
    anthropic: () => anthropicPlugin(options),
    gemini: () => geminiPlugin(options),
    copilot: () => copilotPlugin({
      models: [{ id: "gpt-6-luna" }],
      fetch: options.fetch,
      authStore: memoryCopilotCredentialStore({ version: 1, clientId: "offline",
        github: { token: "offline", scope: "read:user" } }),
      dialect: { promptCacheKey: "chat-fixture" },
    }),
  }[protocol]()
}

async function exercise({ protocol, data, overrides }: Row) {
  const calls: unknown[] = []
  const peer = createServer((request, response) => {
    let input = ""
    request.setEncoding("utf8")
    request.on("data", chunk => { input += chunk })
    request.on("end", () => {
      calls.push(JSON.parse(input))
      response.writeHead(200, { "content-type": "text/event-stream", connection: "close" })
      response.end(data)
    })
  })
  await new Promise<void>(resolve => peer.listen(0, "127.0.0.1", resolve))
  const address = peer.address()
  if (!address || typeof address === "string") throw Error("missing address")
  const model = providerPlugin(protocol, `http://127.0.0.1:${address.port}`)
  const provider = protocol === "chat" || protocol === "responses" ? "openai" : protocol
  const runtime = await createAgentRuntime({ providers: [model] })
  try {
    const agent = runtime.agent({ id: "a", instructions: "Reply.", model: { provider, id: "gpt-6-luna" },
      effort: "high", maxTokens: 8192, compaction: false })
    const session = agent.createSession({ memory: false })
    const results: unknown[] = []
    for (const maxTokens of overrides) {
      const response = await session.run("hello", maxTokens == null ? {} : { maxTokens })
      results.push({ text: response.text, end: response.endReason.kind, usage: response.usage.reported,
        authoritative: response.usage.authoritative })
    }
    await session.close()
    return { calls, results }
  } finally {
    await runtime.close()
    await new Promise<void>(resolve => peer.close(() => resolve()))
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const rows = JSON.parse(readFileSync(join(dirname(parity), "generation.json"), "utf8")) as Row[]
it.each(rows)("sends the requested effort and output limit over $protocol", async row => {
  expect(await exercise(row)).toEqual(row.expected)
})

it("rejects empty effort and zero output limits before the model", async () => {
  const plugin = providerPlugin("responses", "http://127.0.0.1:1/")
  const runtime = await createAgentRuntime({ providers: [plugin] })
  const base = { id: "a", instructions: "Reply.", model: { provider: "openai", id: "gpt-6-luna" } }
  try {
    expect(() => runtime.agent({ ...base, effort: " \ufeff " })).toThrow("agent effort must be a non-empty string")
    expect(() => runtime.agent({ ...base, maxTokens: 0 })).toThrow("agent maxTokens must be a positive safe integer")
    const session = runtime.agent(base).createSession()
    await expect(session.run("hello", { maxTokens: 0 })).rejects
      .toThrow("Runtime invocation maxTokens must be a positive safe integer")
    await session.close()
  } finally {
    await runtime.close()
  }
})
