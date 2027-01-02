import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentTeam, createDefinedAgentTeam, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { createMcpServer } from "@alvin0/ai-agent-sdk-mcp-server"
import { answer, batch, fixture, Script } from "./upgrade-fixture"

async function invoke(maxToolResultBytes: number) {
  const t = defineTool({ name: "t", description: "t", parameters: { type: "object" }, execute: () => "hé" })
  const run = await fixture({ def: { tools: [t] }, replies: [batch(), answer()],
    session: { runtimeLimits: { maxToolResultBytes } } })
  await run.run()
  const result = run.events.find(e => e.type === "tool-result")?.result
  if (!result) throw Error("no tool result")
  return result
}

it("includes the result envelope and counts UTF-8 bytes exactly once", async () => {
  const sample = await invoke(1024)
  const bytes = new TextEncoder().encode(JSON.stringify(sample)).byteLength
  expect(sample).not.toHaveProperty("error")
  expect(await invoke(bytes)).toEqual(sample)
  expect((await invoke(bytes - 1)).error?.code).toBe("INVALID_TOOL_RESULT")
})

async function member(maxMetadataBytes: number) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new Script([]))
  const agent = defineAgent({ id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "x" })
  const team = new AgentTeam({ id: "desk", maxMetadataBytes })
  try {
    createDefinedAgentTeam({ team, registry, members: [{ agent, description: "hé" }] })
  } finally {
    await team.dispose()
  }
}

it("bounds the UTF-8 member description without JSON quotes", async () => {
  await expect(member(3)).resolves.toBeUndefined()
  await expect(member(2)).rejects.toThrow(/description/)
})

it("accepts the exact MCP request body before parsing JSON", async () => {
  const body = JSON.stringify({ jsonrpc: "2.0", id: "hé", method: "tools/list" })
  const bytes = new TextEncoder().encode(body).byteLength
  for (const maxRequestBytes of [bytes, bytes - 1]) {
    const server = createMcpServer({ id: "desk", maxRequestBytes })
    const response = await server.handle(new Request("https://fixture.invalid/mcp", {
      method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream" },
      body,
    }))
    expect(response.status).toBe(maxRequestBytes === bytes ? 200 : 413)
    if (response.ok) expect(await response.text()).toContain('"tools":[]')
  }
})
