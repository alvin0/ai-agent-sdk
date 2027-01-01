import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ToolCallId } from "@alvin0/ai-agent-sdk-core"
import { createMcpHttpClient } from "@alvin0/ai-agent-sdk-mcp/client"

const fixture = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const { data: samples } = JSON.parse(readFileSync(join(dirname(fixture), "companion_numbers.json"), "utf8"))

function result(method: string) {
  if (method === "initialize") return {
    protocolVersion: "2025-11-25", capabilities: { tools: {} }, serverInfo: { name: "probe", version: "1" },
  }
  if (method === "tools/list") return {
    tools: [{ name: "read", description: "Read a measurement", inputSchema: { type: "object" } }],
  }
  if (method === "tools/call") return { content: [{ type: "text", text: "ok" }], structuredContent: samples }
  throw new Error(method)
}

it("keeps the exact numbers a remote tool returns in structured content", async () => {
  const connection = createMcpHttpClient({
    serverName: "m", url: "https://fixture.example/mcp", protocol: "legacy", reconnect: false, legacySse: false,
    transport: { async fetch(input, init) {
      const request = new Request(input, init)
      if (request.method !== "POST") return new Response(null, { status: 405 })
      const message = await request.json() as { method: string; id?: number }
      if (!("id" in message)) return new Response(null, { status: 202 })
      return Response.json({ jsonrpc: "2.0", id: message.id, result: result(message.method) })
    } },
  })
  try {
    await connection.connect()
    const name = connection.tools.names()[0]!
    const tool = connection.tools.get(name)!
    const answer = await tool.execute({}, {
      toolName: name, callId: ToolCallId("read"), signal: new AbortController().signal,
      turn: 1, step: 1, addContext() {}, concludeTurn() {},
    })
    expect(answer).toMatchObject({ structuredContent: samples })
  } finally {
    await connection.close()
  }
})
