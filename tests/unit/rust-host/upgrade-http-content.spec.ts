import { readFileSync } from "node:fs"
import { createServer } from "node:http"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime, createUserMessage, type MessageSource,
  type RuntimeAgentInvocationOptions } from "@alvin0/ai-agent-sdk-core"
import { openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"
import { anthropicPlugin } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiPlugin } from "@alvin0/ai-agent-sdk-provider-gemini"
import type { ProviderCatalogModel } from "@alvin0/ai-agent-sdk-provider-http"

type Protocol = "responses" | "chat" | "anthropic" | "gemini"
interface Row {
  protocol: Protocol
  variant: string
  override?: boolean
  model?: Omit<ProviderCatalogModel, "id">
  options?: Pick<RuntimeAgentInvocationOptions, "documentPolicy" | "imagePolicy">
  content: "both" | "image" | "document" | "file" | "url"
  source?: MessageSource
  expected?: unknown
}
const id = "gpt-6-luna"

function providerPlugin(row: Row, url: string) {
  const options = {
    apiKey: "fixture", models: [{ id, ...row.model }], defaultContextWindow: 16384, defaultMaxTokens: 1111,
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
      calls.push(JSON.parse(input))
      response.writeHead(200, { "content-type": "text/event-stream", connection: "close" })
      response.end(data)
    })
  })
  await new Promise<void>(resolve => peer.listen(0, "127.0.0.1", resolve))
  const address = peer.address()
  if (!address || typeof address === "string") throw Error("missing address")
  try {
    const url = `http://127.0.0.1:${address.port}`
    const plugin = providerPlugin(row, url)
    const other: Row = { protocol: "anthropic", variant: row.variant, content: row.content }
    const providers = row.override ? [providerPlugin(other, url), plugin] : [plugin]
    const runtime = await createAgentRuntime({ providers })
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
    return { calls, error: { name: error.name, message: error.message, code, ...detail } }
  } finally {
    await new Promise<void>(resolve => peer.close(() => resolve()))
  }
}

async function invoke(runtime: Awaited<ReturnType<typeof createAgentRuntime>>, row: Row) {
  const provider = row.protocol === "chat" || row.protocol === "responses" ? "openai" : row.protocol
  const base = row.override ? "anthropic" : provider
  const agent = runtime.agent({ id: "a", instructions: "Reply.", model: { provider: base, id },
    compaction: false })
  const session = agent.createSession({ memory: false })
  try {
    const options = row.override ? { ...row.options, model: { provider, id } } : row.options
    const response = await session.run(input(row.content, row.source), options)
    const entry = session.snapshot().history.entries.find(item => item.event.kind === "user")
    if (entry?.event.kind !== "user") throw Error("missing user history")
    const { source, content } = entry.event.message
    return { text: response.text, end: response.endReason.kind, source, content }
  } finally {
    await session.close()
  }
}

function input(kind: Row["content"], source: MessageSource = {kind:"user"}) {
  const image = { type: "image", detail: "high",
    source: { kind: "base64", mediaType: "image/png", data: "YQ==" } } as const
  const document = { type: "document", filename: "brief.pdf", title: "Title", pages: 2, context: "facts",
    source: documentSource(kind) } as const
  return createUserMessage({ source, content: [
    { type: "text", text: "hello" }, ...kind === "both" || kind === "image" ? [image] : [],
    ...kind === "image" ? [] : [document],
  ] })
}

function documentSource(kind: Row["content"]) {
  if (kind === "url") return { kind: "url", url: "https://offline.invalid/brief.pdf" } as const
  if (kind === "file") return { kind: "file", fileId: "file-9" } as const
  return { kind: "base64", mediaType: "application/pdf", data: "JVBERi0=" } as const
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
function read(name: string) {
  return JSON.parse(readFileSync(join(dirname(parity), name), "utf8"))
}
const frames: {protocol: Protocol; data: string}[] = read("generation.json")
const rows: Row[] = read("content_input.json")
it.each(rows)("applies $variant over $protocol", async row => {
  const source = frames.find(item => item.protocol === row.protocol)
  if (!source) throw Error("missing protocol fixture")
  expect(await exercise(row, source.data)).toEqual(row.expected)
})
