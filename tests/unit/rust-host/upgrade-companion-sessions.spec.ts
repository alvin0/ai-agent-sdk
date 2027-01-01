import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { createMcpHttpClient } from "@alvin0/ai-agent-sdk-mcp/client"
import { createMcpServer } from "@alvin0/ai-agent-sdk-mcp-server"
import { DefinedAgentA2AExecutor } from "@alvin0/ai-agent-sdk-a2a/server"
import { A2A_PROTOCOL_VERSION } from "@a2a-js/sdk"
import { DefaultExecutionEventBus, RequestContext, ServerCallContext } from "@a2a-js/sdk/server"
import { gate } from "./team-script-fixture"
import { tool } from "./upgrade-fixture"

function start(executor: DefinedAgentA2AExecutor, id: string) {
  const bus = new DefaultExecutionEventBus()
  const states: number[] = []
  bus.on("event", event => {
    if (event.kind === "statusUpdate") states.push(event.data.status!.state)
  })
  const message = {
    messageId: id, taskId: id, contextId: "context", role: 1, metadata: undefined, extensions: [], referenceTaskIds: [],
    parts: [{ content: { $case: "text" as const, value: "work" }, mediaType: "text/plain",
      filename: "", metadata: undefined }],
  }
  const request = { tenant: "", message, configuration: undefined, metadata: undefined }
  const server = new ServerCallContext({ requestedVersion: A2A_PROTOCOL_VERSION })
  const ctx = new RequestContext(request, id, "context", server)
  return { bus, states, run: executor.execute(ctx, bus) }
}

async function creation(reject = false) {
  const entered = gate()
  const ready = gate()
  let calls = 0
  const agent = defineAgent({ id: "peer", provider: "p", model: "gpt-6-luna", instructions: "Work." })
  const executor = new DefinedAgentA2AExecutor({ agent, async createSession() {
    calls++
    entered.open()
    await ready.passed()
    if (reject && calls === 1) throw new Error("factory")
    return { run: async () => ({ text: "ok", outcome: { completed: true, reason: { kind: "completed" } } }) } as never
  } })
  try {
    const first = start(executor, "one")
    await entered.passed()
    const second = start(executor, "two")
    await new Promise(resolve => setImmediate(resolve))
    if (reject) {
      ready.open()
      await Promise.all([first.run, second.run])
      const later = start(executor, "three")
      await later.run
      return { calls, first: first.states, second: second.states, later: later.states }
    }
    await executor.cancelTask("one", first.bus)
    await first.run
    ready.open()
    await second.run
    return { calls, first: first.states, second: second.states }
  } finally {
    ready.open()
    await executor.dispose()
  }
}
async function disposal() {
  const entered = gate()
  const ready = gate()
  const agent = defineAgent({ id: "peer", provider: "p", model: "gpt-6-luna", instructions: "Work." })
  const executor = new DefinedAgentA2AExecutor({ agent, async createSession() {
    entered.open()
    await ready.passed()
    return {} as never
  } })
  const first = start(executor, "one")
  await entered.passed()
  let done = false
  const closing = executor.dispose().then(() => { done = true })
  try {
    await new Promise(resolve => setImmediate(resolve))
    return done
  } finally {
    ready.open()
    await Promise.all([closing, first.run])
  }
}

async function mcpBlocks(observed: boolean) {
  const make = (name: string, block: object) => ({ ...tool(undefined, name), render: () => [block] })
  const cycle: { self?: object } = {}
  cycle.self = cycle
  const catalog = new ToolRegistry()
  for (const item of [
    make("text", { type: "text", text: "x", phase: undefined }), make("plain", { type: "text", text: "x" }),
    make("thought", { type: "reasoning", text: "work", signature: undefined }),
    make("other", { type: "detail", detail: "hidden", source: undefined }),
    make("extra", { type: "text", text: "kept", extension: cycle }),
    make("opaque", { type: "detail", extension: 8n }),
    make("image", { type: "image",
      source: { kind: "base64", mediaType: "image/png", data: "YQ==" }, detail: undefined }),
  ]) catalog.register(item as never)
  const server = createMcpServer({ id: "x", tools: catalog, ...observed ? { onError() {} } : {} })
  const connection = createMcpHttpClient({ serverName: "x", url: "https://mcp.example.test/api", reconnect: false,
    transport: { fetch: async (input, init) => server.handle(new Request(input, init)) } })
  await connection.connect()
  const rows: unknown[] = []
  try {
    for (const name of ["text", "plain", "image", "thought", "other", "extra", "opaque"]) {
      const reply = await connection.withClient(client => client.callTool({ name, arguments: {} }))
        .then(r => [r.isError ?? false, r.content], e => String(e).slice(0, 300))
      rows.push([name, reply])
    }
    return rows
  } finally { await connection.closeWithReport() }
}

async function sample() {
  return { creation: await creation(), rejection: await creation(true), disposedEarly: await disposal(),
    blocks: await mcpBlocks(false), observed: await mcpBlocks(true) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("preserves a shared session for a second task and renders optional block fields", async () => {
  const expected = readFileSync(join(dirname(parity), "companion_sessions.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
