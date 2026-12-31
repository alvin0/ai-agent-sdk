// Commands and resulting member events from the public TypeScript 0.1.19 API.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, defineTool } from "../../../packages/core/src/agent/index.ts"
import { gate, openScript } from "./team-script-fixture.ts"

interface Request {
  name: string
  task: string
  context: string
  role?: string
  specialty?: string
  dependsOn: string[]
  writes: string[]
}

type Event = {
  hookEventName: string
  reason?: unknown
  task?: string
  agentId?: string
  conversationId?: string
  agentType?: string
  lastAssistantMessage?: string
  stopHookActive?: boolean
}
type Mode = "ok" | "start-block" | "stop-block" | "failure" | "definition" | "session" | "cancel" | "timeout"
type Log = unknown[]

function details(input: Event) {
  const { hookEventName, agentId, agentType, task, lastAssistantMessage, stopHookActive } = input
  return [hookEventName, agentId ?? null, agentType ?? null, task ?? null,
    lastAssistantMessage ?? null, stopHookActive ?? null]
}

function taskHooks(mode: Mode, log: Log) {
  let blocked = false
  const handler = (input: Event) => {
    const { hookEventName } = input
    log.push(details(input))
    if (mode === "start-block" && hookEventName === "SubagentStart") {
      return { decision: "block", reason: "do not delegate" }
    }
    if (mode === "stop-block" && !blocked && hookEventName === "SubagentStop") {
      blocked = true
      return { decision: "block", reason: "one more pass" }
    }
    return undefined
  }
  return { SubagentStart: [{ handler }], SubagentStop: [{ handler }] }
}

function tool(name: string) {
  return defineTool({ name, description: name, parameters: { type: "object" }, execute: () => "ok" })
}

function factory(mode: Mode, log: Log) {
  return {
    workerTemplate: undefined,
    async workerFactory({ name, task, context, specialty, role, writes, dependsOn }: Request) {
      log.push(["definition", name, task, context, specialty ?? null, role ?? null, writes, dependsOn])
      if (mode === "definition") throw new Error("definition failed")
      if (mode === "timeout") return await new Promise<never>(() => {})
      return defineAgent({
        id: "member-" + name, provider: "offline", model: "gpt-6-luna", mode: "basic", compaction: false,
        instructions: "Private " + name, tools: [tool("own_" + name)],
      })
    },
    workerSessionOptions: { tools: [tool("base")], conversationId: "fallback" },
    async workerSessionOptionsFactory({ name }: Request) {
      log.push(["session", name])
      if (mode === "session") throw new Error("options failed")
      return { conversationId: "chat-" + name, tools: name === "alpha" ? [tool("scoped")] : undefined }
    },
  }
}

async function attempt<T>(task: Promise<T>) {
  try {
    return { value: await task ?? null }
  } catch (error) {
    const e = error as Error & { code?: string }
    return { error: [e.code ?? null, e.message] }
  }
}

const first = { name: "alpha", task: "check", specialty: "audit", writes: ["one"] }
async function example(mode: Mode) {
  const log: Log = []
  const initial = mode === "failure" ? { fail: "declined" } : { text: "checked" }
  const { team, requests } = openScript({ alpha: [initial, { text: "revised" }], beta: [{ text: "done" }] }, {
    ...factory(mode, log), team: { id: "project" }, leadSessionOptions: { conversationId: "lead-chat" },
    spawnTimeoutMs: mode === "timeout" ? 30 : 1000, lifecycleHooks: taskHooks(mode, log),
  })
  try {
    const signal = mode === "cancel" ? AbortSignal.abort(new Error("cancelled by caller")) : undefined
    const ready = await attempt(team.spawn(first, signal))
    const result = ready.value ? await attempt(team.awaitWorker("alpha")) : null
    if (mode === "ok") {
      await team.spawn({ name: "beta", task: "publish", dependsOn: ["alpha"] })
      await team.awaitWorker("beta")
    }
    const members = team.team.members().map(({ name, agentId, conversationId }) => [name, agentId, conversationId])
    const workers = team.workers().map(({ name, status, error, result }) => [name, status, error ?? null,
      result?.text ?? null])
    const calls = requests.map(r => [
      (r.system ?? "").match(/Private \w+/)?.[0] ?? null,
      r.tools?.map(t => t.name).filter(n => /^(base|scoped|own_)/.test(n)) ?? [],
      JSON.stringify(r.messages).includes("one more pass"),
    ])
    return { mode, id: team.team.id, lead: team.lead.conversationId, spawn: ready.error ?? "ok", result,
      members, workers, calls, log }
  } finally { await team.dispose(); await team.team.dispose() }
}

async function delegate(held: boolean) {
  const ready = gate()
  const log: Log = []
  const { team, inputs } = openScript({
    lead: [["spawn_agent", first], {
      after: async () => { ready.open() }, call: ["wait_agents", { targets: ["alpha"] }],
    }, { text: "lead answer" }],
    alpha: [{ ...(held ? { after: ready.passed } : {}), text: "checked" }],
  }, { ...factory("ok", log), team: { id: "project" }, modelToolSurface: "lean",
    leadSessionOptions: { conversationId: "lead-chat" }, lifecycleHooks: taskHooks("ok", log) })
  try {
    const results: string[] = []
    const reply = await team.run("send", { onEvent(event) {
      if (event.type !== "tool-result") return
      for (const block of event.result.content) if (block.type === "text") results.push(block.text)
    } })
    const members = team.team.members().map(({ name, agentId, conversationId }) => [name, agentId, conversationId])
    const notices = inputs.filter(i => i.startsWith("Managed worker settlement"))
    return { mode: "delegated", held, members, results, log, notices, text: reply.text }
  } finally { await team.dispose(); await team.team.dispose() }
}

async function sample() {
  const rows = []
  for (const mode of ["ok", "definition", "session", "failure",
    "start-block", "stop-block", "cancel", "timeout"] as const) {
    rows.push(await example(mode))
  }
  return [...rows, await delegate(false), await delegate(true)]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("binds each worker to its own session, identity and subagent lifecycle", async () => {
  expect(await sample()).toEqual(JSON.parse(readFileSync(join(dirname(parity), "team_wiring.json"), "utf8")))
})
