import { execFileSync } from "node:child_process"
import { expect, it } from "vitest"

// One real process per case. Unref unrelated timers (especially the ten-minute model idle timeout)
// and watch whether the chosen deadline keeps an otherwise idle script alive, as on 0.1.19.
const source = `
import { ModelRegistry, ModelAdapter, ToolCallId } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool, createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
const mode = process.env.CLOCK_PROBE
const limit = mode === "mail" ? 60000 : 873
const schedule = globalThis.setTimeout
const timeout = AbortSignal.timeout.bind(AbortSignal)
let observed = false, elapsed = false, armed = 0
function identify(ms) {
  if (ms < limit - 140 || ms > limit + 2) return false
  if (!armed++) schedule(() => { elapsed = true }, ms - 10).unref()
  return true
}
globalThis.setTimeout = (fn, ms, ...args) => {
  // Register the unreferenced marker first. A preemption between registrations must not delay it.
  identify(ms)
  const handle = schedule(fn, ms, ...args)
  // A wait may fire just before its deadline. Its remaining few milliseconds must stay referenced.
  // Isolate only the model idle, settlement, MCP transport and close-case observer timers.
  if (ms === 600000 || ms === 30000 || (mode === "mcp" && ms === 60000)
    || (mode === "close" && ms === 10000)) handle.unref()
  return handle
}
AbortSignal.timeout = ms => {
  identify(ms)
  return timeout(ms)
}
process.on("exit", () => console.log(JSON.stringify({ mode, observed, armed, early: !elapsed })))

const idle = () => new Promise(() => {})
const hold = () => { observed = true; return idle() }
const options = { provider: "offline", model: "gpt-6-luna", mode: "basic", compaction: false }
const registry = new ModelRegistry()
const lead = defineAgent({ ...options, id: "lead", instructions: "Lead." })
async function protocols() {
  if (mode === "mcp") {
    const { createMcpHttpClient } = await import("@alvin0/ai-agent-sdk-mcp/client")
    const client = createMcpHttpClient({
      serverName: "files", url: "https://files.example/mcp", reconnect: false, protocol: "legacy", legacySse: false,
      operationTimeoutMs: limit, transport: { fetch: hold },
    })
    return client.connect()
  }
  const { createAgentCardFromDefinition } = await import("@alvin0/ai-agent-sdk-a2a/server")
  const { createA2AAgentLink } = await import("@alvin0/ai-agent-sdk-a2a/client")
  const agentCard = createAgentCardFromDefinition(lead, { url: "https://example.invalid/rpc" })
  const link = await createA2AAgentLink({ agentCard, timeoutMs: limit, fetch: hold })
  return link.send({
    teamId: "t", sender: "a", senderAgentId: "a", messageId: "m", content: [{ type: "text", text: "x" }],
  })
}
function call(name, args, count) {
  const block = { type: "tool-call", id: ToolCallId("c" + count), name, arguments: JSON.stringify(args) }
  return [{ type: "block-end", index: 0, block }, { type: "finish", reason: { kind: "tool-calls" } }]
}
let team
const model = new class extends ModelAdapter {
  count = 0
  async *stream({ system }) {
    if (mode === "run" || mode === "turn" || mode === "idle") return await hold()
    if (["tool", "program", "body"].includes(mode)) { yield* call("hang", {}, 1); return }
    if (!system.includes("Lead.")) {
      if (mode === "join") { team.awaitWorker("alpha", { timeoutMs: limit }).catch(() => {}); return await hold() }
      return await idle()
    }
    const next = {
      mail: ["send_input", { target: "alpha", message: "next" }],
      progress: ["progress_updates", { interval_ms: limit }],
      wait: ["wait_agents", { targets: ["alpha"], timeout_ms: limit }],
    }
    const row = [["spawn_agent", { name: "alpha", task: "first" }], next[mode]][this.count++]
    if (row) { yield* call(...row, this.count); return }
    if (mode === "mail") {
      const receipt = await team.team.sendMessage({
        from: "lead", target: "alpha", message: "mail", delivery: "wakeup",
      })
      if (receipt.status !== "accepted") throw Error("mail not pending")
    }
    if (mode === "progress" && !team.progressUpdates().active) throw Error("no progress timer")
    return await hold()
  }
}
registry.registerAdapter(["offline"], model)
function run() {
  if (["a2a", "mcp"].includes(mode)) return protocols()
  const limits = {
    run: "modelTimeoutMs", turn: "maxTurnDurationMs", idle: "modelIdleTimeoutMs", tool: "maxToolDurationMs",
  }
  if (mode in limits || mode === "body" || mode === "program") {
    const hang = defineTool({ name: "hang", description: "wait", parameters: { type: "object" }, execute: hold,
      ...(mode === "body" && { timeoutMs: limit }) })
    const agent = defineAgent({ ...options, id: "main", instructions: "Run.", tools: [hang] })
    const runtimeLimits = mode === "body" ? {} : { [limits[mode] ?? "maxToolDurationMs"]: limit }
    const grants = mode === "program" ? { experimentalPrograms: [{ tool: "hang", allow: [], maxCalls: 3 }] } : {}
    return agent.createSession({ registry, runtimeLimits, ...grants }).run("do")
  }
  const observer = mode === "observer" || mode === "close"
  team = createManagedAgentTeam({
    registry, lead, workerTemplate: defineAgent({ ...options, id: "worker", instructions: "Work." }),
    delegationMode: "proactive", progressiveToolDisclosure: false,
    progressUpdates: mode === "progress" ? { minIntervalMs: 10, maxIntervalMs: 2000 } : false,
    ...(mode === "mail" && { workerTimeoutMs: limit, team: { operationTimeoutMs: limit } }),
    ...(mode === "peer" && { team: { operationTimeoutMs: limit } }),
    ...(mode === "wait" && { team: { minWaitTimeoutMs: 10, waitTimeoutMs: limit } }),
    ...(observer && {
      observerTimeoutMs: mode === "close" ? 10000 : limit, closeTimeoutMs: mode === "close" ? limit : 10000,
      onWorkerEvent() {
        if (observed) return
        if (mode === "close") queueMicrotask(() => team.closeWorker("alpha").catch(() => {}))
        return hold()
      },
    }),
  })
  if (mode === "peer") {
    team.team.linkAgent({ name: "remote", transport: { protocol: "offline", agentId: "peer", send: hold } })
    return team.team.sendMessage({ from: "lead", target: "remote", message: "hello", delivery: "wakeup" })
  }
  if (observer || mode === "join") return team.spawn({ name: "alpha", task: "first", context: "fresh" })
  return team.run("do")
}
run().catch(error => { if (!observed) { console.error(error); process.exitCode = 1 } })
`

const cases = {
  mail: true, observer: false, close: true, progress: true, peer: true, join: false, wait: false,
  run: false, turn: true, idle: false, tool: true, body: false, program: false, mcp: false, a2a: true,
}

it.each(Object.entries(cases))("matches process lifetime for %s", (mode, early) => {
  const flags = process.env.SDK_TEST_RUST_BACKEND === "wasm" ? ["--no-addons"] : []
  const result = execFileSync(process.execPath, [...flags, "--input-type=module"], {
    input: source, encoding: "utf8", timeout: 5000, env: { ...process.env, CLOCK_PROBE: mode },
  })
  const record = JSON.parse(result.trim())
  expect(record).toMatchObject({ mode, observed: true, early })
  // The turn budget is sampled between steps and does not arm a timer.
  expect(record.armed > 0).toBe(mode !== "turn")
}, 10000)
