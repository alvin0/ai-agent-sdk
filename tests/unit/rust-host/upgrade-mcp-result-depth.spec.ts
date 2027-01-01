import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ToolCallId, type JsonObject, type JsonValue } from "@alvin0/ai-agent-sdk-core"
import { createMcpHttpClient } from "@alvin0/ai-agent-sdk-mcp/client"

function sampleData(depth: number): JsonObject {
  let data: JsonValue = 7
  for (let i = 0; i < depth; i++) data = [data]
  return { data }
}

function response(method: string, data: JsonObject, field: string) {
  if (method === "initialize") return {
    protocolVersion: "2025-11-25", capabilities: { tools: {}, resources: {}, prompts: {} },
    serverInfo: { name: "probe", version: "1" },
  }
  if (method === "tools/list") return {
    tools: [{ name: "read", description: "Read a measurement", inputSchema: { type: "object" } }],
  }
  const text = JSON.stringify(data)
  if (method === "resources/read") return { contents: [{ uri: "file:///mock", text }], _meta: data }
  if (method === "prompts/get") return { messages: [{ role: "user", content: { type: "text", text } }], _meta: data }
  if (method !== "tools/call") throw new Error(method)
  const content = [{ type: "text", text: field === "text" ? text : "ok" }]
  if (field === "meta") return { content, _meta: data }
  if (field === "structured") return { content, structuredContent: data }
  return { content }
}

async function attempt(work: () => Promise<unknown>, data: JsonObject) {
  try {
    const answer = await work()
    const body = JSON.stringify(answer)
    return { data: body.includes(JSON.stringify(data)), meta: body.includes('"_meta"'), text: body.includes("[[7]]") }
  } catch (error) {
    return String(error)
  }
}

async function run(depth: number) {
  const data = sampleData(depth)
  let field = "structured"
  let sent = false
  const connection = createMcpHttpClient({
    serverName: "m", url: "https://fixture.example/mcp", protocol: "legacy", reconnect: false, legacySse: false,
    transport: { async fetch(input, init) {
      const request = new Request(input, init)
      if (request.method !== "POST") return new Response(null, { status: 405 })
      const message = await request.json() as { method: string; id?: number; params?: { arguments?: JsonObject } }
      if (!("id" in message)) return new Response(null, { status: 202 })
      if (field === "args") sent = JSON.stringify(message.params?.arguments) === JSON.stringify(data)
      const result = response(message.method, data, field)
      return Response.json({ jsonrpc: "2.0", id: message.id, result })
    } },
  })
  try {
    await connection.connect()
    const name = connection.tools.names()[0]!
    const tool = connection.tools.get(name)!
    const execute = async () => await tool.execute(field === "args" ? data : {}, {
      toolName: name, callId: ToolCallId("read"), signal: new AbortController().signal,
      turn: 1, step: 1, addContext() {}, concludeTurn() {},
    })
    const value = await execute().then(v => JSON.stringify(v), String)
    field = "meta"
    const raw = await attempt(() => connection.withClient(c => c.callTool({ name: "read" })), data)
    const meta = await attempt(execute, data)
    field = "text"
    const text = await attempt(execute, data)
    field = "args"
    const args = await attempt(execute, data)
    field = "other"
    const resource = await attempt(() => connection.withClient(c => c.readResource({ uri: "file:///mock" })), data)
    const prompt = await attempt(() => connection.withClient(c => c.getPrompt({ name: "p" })), data)
    return { depth, value, raw, meta, text, args, sent, resource, prompt }
  } finally {
    await connection.close()
  }
}

async function sample() {
  const rows = []
  for (const depth of [2, 124, 125, 126, 127, 128, 200]) rows.push(await run(depth))
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("preserves MCP arguments, results, prompts and resources through deep payloads", async () => {
  const expected = readFileSync(join(dirname(parity), "mcp_result_depth.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
