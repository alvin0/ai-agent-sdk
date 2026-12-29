import { readFileSync } from "node:fs"
import { expect, it } from "vitest"
import { ModelRegistry, type GenerateOptions, type StreamChunk } from "../../../packages/core/src/index.ts"
import { defineAgent, defineTool } from "../../../packages/core/src/agent/index.ts"
import { gate, openScript, ScriptModel } from "./team-script-fixture.ts"

const path = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const { delegation } = JSON.parse(readFileSync(path, "utf8")) as { delegation: Record<string, unknown> }
const names = ["alpha", "beta"]
const ask = (name: string) => ["spawn_agent", { name, task: "Read " + name, context: "fresh" }] as const

class Meter extends ScriptModel {
  override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
    for await (const chunk of super.stream(options)) {
      if (chunk.type === "finish") {
        yield { type: "usage", usage: {
          inputTokens: 3, outputTokens: 2, totalTokens: 31, cacheReadTokens: 7,
          cacheWriteTokens: 11, reasoningTokens: 1,
        } }
      }
      yield chunk
    }
  }
}

function tools(mode: string) {
  const both = gate(), release = gate()
  const called: string[] = [], stopped: string[] = []
  const inspect = defineTool({
    name: "inspect", description: "Read data",
    parameters: { type: "object", properties: { worker: { type: "string" } }, required: ["worker"] },
    async execute(input: unknown, context) {
      const { worker } = input as { worker: string }
      called.push(worker)
      if (called.length === 2) both.open()
      if (mode === "cancel" || mode === "close") {
        await new Promise<void>(resolve => context.signal.addEventListener("abort", () => resolve(), { once: true }))
        stopped.push(worker)
        return "stopped"
      }
      await release.passed()
      if (mode === "tool" && worker === "beta") throw new Error("inspect failed")
      return "checked " + worker
    },
  })
  const workerTemplate = defineAgent({ id: "worker", model: "gpt-6-luna", provider: "offline",
    mode: "basic", compaction: false, instructions: "Work.", tools: [inspect] })
  return { workerTemplate, called, stopped, both, release }
}

function delegationRun(mode: string) {
  const registry = new ModelRegistry()
  const { workerTemplate, ...checks } = tools(mode)
  const adapter = new Meter({
    lead: [ask("alpha"), ask("beta"), ["wait_agents", { targets: names }], { text: "lead done" }],
    alpha: [["inspect", { worker: "alpha" }], { text: "alpha done" }],
    beta: [["inspect", { worker: "beta" }], mode === "failure" ? { fail: "lost beta" } : { text: "beta done" }],
  })
  registry.registerAdapter(["offline"], adapter)
  const { team, events } = openScript({}, {
    registry, workerTemplate, maxWorkers: 2, modelToolSurface: "lean",
    ...mode === "budget" ? { leadSessionOptions: { runtimeLimits: { maxTotalTokens: 20 } } } : {},
  })
  return { team, events, adapter, ...checks }
}

function closeOrder(events: ReturnType<typeof openScript>["events"]) {
  const order: string[] = []
  for (const event of events) {
    if (event.type !== "team-timeline") continue
    if (event.kind === "worker-settled" || event.kind === "member-settled") {
      order.push([event.kind, event.member, event.status, event.usage?.reported.totalTokens].join(" "))
    } else if (event.kind === "slot-released" || event.kind === "member-closed") {
      order.push([event.kind, event.member].join(" "))
    }
  }
  expect(order).toEqual([
    "member-settled alpha aborted 31", "member-settled beta aborted 31", "member-settled lead aborted 93",
    "slot-released alpha", "worker-settled alpha cancelled 31", "member-closed alpha",
    "slot-released beta", "worker-settled beta cancelled 31", "member-closed beta",
  ])
}

it.each(Object.keys(delegation))("shares two delegated tools with the Rust SDK on %s", async mode => {
  const { team, events, adapter, called, stopped, both, release } = delegationRun(mode)
  const token = new AbortController()
  try {
    const done = team.run("delegate", { signal: token.signal }).then(r => r.text, (e: Error) => e.message)
    if (mode !== "budget") await both.passed()
    if (mode === "cancel") token.abort(new Error("stop"))
    if (mode === "close") await team.dispose()
    release.open()
    const result = await done
    if (mode === "close") closeOrder(events)
    const members = team.snapshot().members.map(({ name, usage, modelCalls }) =>
      ({ name, tokens: usage?.reported.totalTokens, calls: modelCalls }))
    const total = members.reduce((sum, row) => sum + (row.tokens ?? 0), 0)
    expect({ result, called: called.sort(), stopped: stopped.sort(), members, total }).toEqual(delegation[mode])
    if (mode === "tool") expect(adapter.log).toContain("beta 2: = [TOOL_FAILED] inspect failed")
    if (result === "lead done") {
      const input = adapter.log.find(row => row.startsWith("lead 4:"))
      expect(input).toContain("alpha done")
      expect(input).toContain(mode === "failure" ? "lost beta" : "beta done")
    }
  } finally {
    release.open()
    await team.dispose()
  }
})

function settlements(events: ReturnType<typeof openScript>["events"]) {
  return events.flatMap(event => {
    if (event.type !== "team-timeline" || event.kind !== "member-settled") return []
    return [[event.member, event.status, event.usage?.reported.totalTokens]]
  })
}

it("replaces a reused worker name in the snapshot and publishes both bills", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new Meter({ alpha: [{ text: "A" }, { text: "B" }] }))
  const { team, events } = openScript({}, { registry, delegationMode: "explicit", collaboration: false })
  try {
    for (const text of ["A", "B"]) {
      await team.spawn({ name: "alpha", task: "Read alpha", context: "fresh" })
      expect(await team.awaitWorker("alpha")).toMatchObject({ text })
      await team.closeWorker("alpha")
    }
    expect(settlements(events)).toEqual([["alpha", "success", 31], ["alpha", "success", 31]])
    const rows = team.snapshot().members.filter(row => row.name === "alpha")
    expect(rows.map(row => [row.modelCalls, row.runs, row.usage?.reported.totalTokens])).toEqual([[1, 1, 31]])
  } finally {
    await team.dispose()
    await team.team.dispose()
  }
})

it("publishes the interrupted lead bill when both workers have already finished", async () => {
  const registry = new ModelRegistry()
  const inside = gate(), blocked = gate()
  const pending = { after: async () => { inside.open(); await blocked.passed() } }
  registry.registerAdapter(["offline"], new Meter({
    lead: [ask("alpha"), ask("beta"), ["wait_agents", { targets: names }], pending],
    alpha: [{ text: "a" }], beta: [{ text: "b" }],
  }))
  const { team, events } = openScript({}, { registry, maxWorkers: 2, modelToolSurface: "lean" })
  try {
    const done = team.run("delegate").then(r => r.text, (e: Error) => e.message)
    await inside.passed()
    await team.dispose()
    expect(await done).toBe("managed agent team disposed")
    expect(settlements(events)).toEqual([
      ["alpha", "success", 31], ["beta", "success", 31], ["lead", "aborted", 93],
    ])
    expect(team.snapshot().members.map(row => row.usage?.reported.totalTokens)).toEqual([93, 31, 31])
  } finally {
    blocked.open()
    await team.dispose()
    await team.team.dispose()
  }
})
