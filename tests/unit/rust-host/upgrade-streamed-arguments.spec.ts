import { readFileSync } from "node:fs"
import { createServer } from "node:http"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"

const id = "gpt-6-luna"
function frames(args: string) {
  function frame(delta: object, finish_reason: string | null = null) {
    return "data: " + JSON.stringify({ id: "completion", choices: [{ index: 0, delta, finish_reason }] }) + "\n\n"
  }
  const end = "data: [DONE]\n\n"
  const lead = { index: 0, id: "test", type: "function", function: { name: "t", arguments: args.slice(0, 2) } }
  const tail = { index: 0, function: { arguments: args.slice(2) } }
  return [
    frame({ role: "assistant", tool_calls: [lead] }) + frame({ tool_calls: [tail] }) + frame({}, "tool_calls") + end,
    frame({ role: "assistant", content: "done" }) + frame({}, "stop") + end,
  ]
}

function responseFrames(args: string) {
  const first = { id: "fn", type: "function_call", call_id: "test", name: "t", arguments: "" }
  const last = { ...first, arguments: args, status: "completed" }
  const basic = { id: "msg", type: "message", role: "assistant" }
  const text = { ...basic, status: "completed", content: [{ type: "output_text", text: "done", annotations: [] }] }
  const frame = (type: string, fields: object) =>
    "event: " + type + "\ndata: " + JSON.stringify({ type, ...fields }) + "\n\n"
  function row(start: object, delta: string, item: object) {
    const response = { id: "r", status: "completed", output: [item], usage: { input_tokens: 8, output_tokens: 1 } }
    return frame("response.output_item.added", { output_index: 0, item: start }) + delta +
      frame("response.output_item.done", { output_index: 0, item }) + frame("response.completed", { response })
  }
  const payload = (delta: string) => frame("response.function_call_arguments.delta", {
    item_id: "fn", output_index: 0, delta,
  })
  return [
    row(first, payload(args.slice(0, 2)) + payload(args.slice(2)), last),
    row(basic, frame("response.output_text.delta", {
      item_id: "msg", output_index: 0, content_index: 0, delta: "done",
    }), text),
  ]
}

async function turn(url: string, log: unknown[], chat: boolean) {
  const provider = openAiPlugin({
    apiKey: "fixture", api: chat ? "chat-completions" : "responses", models: [{ id }], defaultContextWindow: 16384,
    async fetch(_: unknown, init?: RequestInit) {
      const response = await fetch(url, init)
      return new Response(response.body, { headers: response.headers })
    },
  })
  const runtime = await createAgentRuntime({ providers: [provider] })
  const tool = defineTool({ name: "t", description: "test", parameters: { type: "object" }, execute(input) {
    log.push(["execute", input])
    return 7
  } })
  try {
    const agent = runtime.agent({ id: "a", instructions: "x", model: { provider: "openai", id }, tools: [tool] })
    const session = agent.createSession({
      memory: false,
      hooks: { async afterToolBatch(batch) {
        log.push(["batch", batch.map(row => [row.toolCallId, row.toolName, row.isError])])
      } },
      interceptors: [{ name: "check", async before(input) {
        log.push(["review", input.args])
        return { kind: "allow" } as const
      } }],
    })
    try {
      return (await session.run("hi")).text
    } catch (error) {
      const e = error as Error & { code?: string }
      return { code: e.code, message: e.message, cause: e.cause instanceof Error ? e.cause.message : String(e.cause) }
    } finally {
      await session.close()
    }
  } finally {
    await runtime.close()
  }
}

async function exerciseOne(args: string, chat: boolean) {
  const log: unknown[] = [], messages: unknown[] = []
  const data = chat ? frames(args) : responseFrames(args)
  const server = createServer((request, response) => {
    let body = ""
    request.setEncoding("utf8")
    request.on("data", x => { body += x })
    request.on("end", () => {
      const parsed: { messages: { role: string }[]; input: { type?: string }[] } = JSON.parse(body)
      response.writeHead(200, { "content-type": "text/event-stream", connection: "close" })
      response.end(data[messages.length] ?? data[1])
      messages.push(chat ? parsed.messages.filter(item => ["assistant", "tool"].includes(item.role)) :
        parsed.input.filter(item => item.type?.startsWith("function_call")))
    })
  })
  await new Promise<void>(resolve => server.listen(0, "127.0.0.1", resolve))
  try {
    const address = server.address()
    if (!address || typeof address === "string") throw Error("no loopback")
    const text = await turn(`http://127.0.0.1:${address.port}`, log, chat)
    return { chat, args, data, text, log, messages }
  } finally {
    await new Promise<void>(resolve => server.close(() => resolve()))
  }
}

async function exercise() {
  const rows = []
  for (const args of ['{"n":', '{"n": 1}', '{"n":1} trailing']) {
    rows.push(await exerciseOne(args, true), await exerciseOne(args, false))
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "streamed_arguments.json"), "utf8"))
it("preserves model arguments through a failed tool preparation and the next request", async () => {
  expect(await exercise()).toEqual(expected)
})
