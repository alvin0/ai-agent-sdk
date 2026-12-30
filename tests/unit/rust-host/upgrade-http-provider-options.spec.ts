import { readFileSync } from "node:fs"
import { createServer } from "node:http"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { AgentSdkError, createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"
import { anthropicPlugin } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiPlugin } from "@alvin0/ai-agent-sdk-provider-gemini"
import type { RuntimeAgentDefinitionInput } from "@alvin0/ai-agent-sdk-core"

type Protocol = "responses" | "chat" | "anthropic" | "gemini"
interface Row {
  protocol: Protocol
  variant: string
  agent?: Pick<RuntimeAgentDefinitionInput, "nativeTools" | "providerOptions" | "toolChoice">
  override?: number
  expected?: unknown
}
const id = "gpt-6-luna"

function providerPlugin(row: Row, url: string) {
  const options = {
    apiKey: "fixture", models: [{ id }], defaultContextWindow: 16384, defaultMaxTokens: 1111,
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
  }[row.protocol]()
}

async function exercise(row: Row, data: string) {
  const calls: unknown[] = []
  const peer = createServer((request, response) => {
    let input = ""
    request.setEncoding("utf8")
    request.on("data", chunk => { input += chunk })
    request.on("end", () => {
      calls.push({ body: JSON.parse(input), caller: request.headers["x-notice"] ?? null })
      response.writeHead(200, { "content-type": "text/event-stream", connection: "close" })
      response.end(data)
    })
  })
  await new Promise<void>(resolve => peer.listen(0, "127.0.0.1", resolve))
  const address = peer.address()
  if (!address || typeof address === "string") throw Error("missing address")
  try {
    const plugin = providerPlugin(row, `http://127.0.0.1:${address.port}`)
    const runtime = await createAgentRuntime({ providers: [plugin] })
    try {
      return { calls, result: await invoke(runtime, row) }
    } finally {
      await runtime.close()
    }
  } catch (error) {
    if (!(error instanceof Error)) throw error
    const code = "code" in error ? error.code : undefined
    const { cause } = error
    const detail = cause instanceof Error ? { cause: cause.message } : {}
    const kind = error instanceof AgentSdkError ? "AgentSdkError" : error.name
    return { calls, error: { kind, message: error.message, code, ...detail } }
  } finally {
    await new Promise<void>(resolve => peer.close(() => resolve()))
  }
}

async function invoke(runtime: Awaited<ReturnType<typeof createAgentRuntime>>, row: Row) {
  const provider = row.protocol === "chat" || row.protocol === "responses" ? "openai" : row.protocol
  const agent = runtime.agent({ id: "a", instructions: "Reply.", model: { provider, id },
    compaction: false, ...row.agent })
  const session = agent.createSession({ memory: false })
  try {
    const response = await session.run("hello", row.override === undefined ? {} : { maxTokens: row.override })
    return { text: response.text, end: response.endReason.kind }
  } finally {
    await session.close()
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
function read(name: string) {
  return JSON.parse(readFileSync(join(dirname(parity), name), "utf8"))
}
const frames: {protocol: Protocol; data: string}[] = read("generation.json")
const rows: Row[] = read("provider_options.json")
it.each(rows)("applies $variant over $protocol", async row => {
  const source = frames.find(item => item.protocol === row.protocol)
  if (!source) throw Error("missing protocol fixture")
  expect(await exercise(row, source.data)).toEqual(row.expected)
})
