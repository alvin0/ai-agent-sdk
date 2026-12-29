import { readFileSync } from "node:fs"
import { createServer } from "node:http"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"
import { anthropicPlugin } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiPlugin } from "@alvin0/ai-agent-sdk-provider-gemini"
import { tool } from "./upgrade-fixture"
import type { Protocol } from "./upgrade-stream-pipeline-fixture"

interface Row {
  name: string
  protocol: Protocol
  data: string
  reported: Record<string, number>
  authoritative: boolean
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const rows = JSON.parse(readFileSync(join(dirname(parity), "http_usage.json"), "utf8")) as Row[]

function plugin(protocol: Protocol, url: string) {
  const options = {
    apiKey: "fixture",
    async fetch(_: unknown, init?: RequestInit) {
      const response = await fetch(url, init)
      return new Response(response.body, { headers: response.headers })
    },
  }
  return {
    responses: () => openAiPlugin(options),
    chat: () => openAiPlugin({ ...options, api: "chat-completions" }),
    anthropic: () => anthropicPlugin(options),
    gemini: () => geminiPlugin(options),
  }[protocol]()
}

it.each(rows)("accounts for $protocol $name over HTTP", async row => {
  const { protocol, data, reported, authoritative, name } = row
  let calls = 0
  let tools = 0
  const peer = createServer((request, response) => {
    calls++
    request.resume()
    response.writeHead(200, { "content-type": "text/event-stream", connection: "close" })
    response.end(data)
  })
  await new Promise<void>(resolve => peer.listen(0, "127.0.0.1", resolve))
  const address = peer.address()
  if (!address || typeof address === "string") throw new Error("missing address")
  const model = plugin(protocol, `http://127.0.0.1:${address.port}`)
  const provider = protocol === "chat" || protocol === "responses" ? "openai" : protocol
  const runtime = await createAgentRuntime({ providers: [model] })
  const agent = runtime.agent({
    id: "a", instructions: "Test", model: { provider, id: "gpt-6-luna" },
    tools: name === "budget" ? [tool(() => ++tools)] : [],
  })
  const session = agent.createSession(name === "budget" ? { runtimeLimits: { maxTotalTokens: 20 } } : {})
  try {
    const { usage, endReason } = await session.run("hello")
    expect([calls, tools]).toEqual([1, 0])
    if (name === "budget") {
      expect(endReason).toEqual({ kind: "budget-exhausted", budget: "tokens", forcedFinalAnswer: false })
    }
    expect(usage.reported).toEqual(reported)
    expect(usage.authoritative).toBe(authoritative)
  } finally {
    await session.close()
    await runtime.close()
    peer.close()
  }
})
