import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { gate } from "./team-script-fixture"
import { answer, batch, call, fixture, say, Script, tool } from "./upgrade-fixture"

type Scenario = "grant" | "deny" | "rewrite" | "broker" | "noHook" | "noBroker" | "update"

async function permission(mode: Scenario) {
  const positions: string[] = []
  const log: string[] = []
  const approvals = { async request() { log.push("broker"); return "allow" } }
  const lifecycleHooks = {
    Notification: [{ handler({ notificationType, ...rest }: {
      notificationType: string; turn?: number; step?: number
    }) {
      if (notificationType !== "approval-pending") return
      log.push(notificationType)
      positions.push(Object.keys(rest).filter(key => key === "step" || key === "turn").sort().join(","))
    } }],
    PermissionRequest: mode === "noHook" ? [] : [{ handler() {
      log.push("request")
      if (mode === "update") return { updatedArgs: { n: 3 } }
      return mode === "rewrite" ? { decision: "allow" } : {}
    } }],
  }
  const interceptors = [{
    name: "check",
    before: () => ({ kind: "ask", reason: "check" }),
    permission() {
      log.push("interceptor")
      if (mode === "rewrite") return { updatedArgs: { n: 2 } }
      if (mode === "broker") return {}
      return { decision: mode === "deny" ? "deny" : "allow" }
    },
  }]
  const session = { interceptors, lifecycleHooks, ...mode === "noBroker" ? {} : { approvals } }
  const f = await fixture({ replies: [batch(), answer()], session })
  await f.run()
  return { log, positions, error: f.events.find(e => e.type === "tool-result")?.result?.error?.code ?? null }
}

interface Result { error?: { code: string }; meta?: unknown }
function describe(result: Result | undefined) {
  return { code: result?.error?.code ?? null, meta: result?.meta ?? null }
}

async function metadata(mode: "timeout" | "plain" | "skip" | "replace" | "preset") {
  const values: unknown[] = [], after: unknown[] = []
  const slow = mode === "timeout" || mode === "plain"
  const t = { ...tool(), timeoutMs: slow ? 40 : 1000,
    meta(value: unknown) { values.push(value ?? null); return { server: "x" } },
    async execute(_: unknown, { signal }: { signal: AbortSignal }) {
      if (!slow) return 7
      await new Promise<void>(resolve => signal.addEventListener("abort", () => resolve(), { once: true }))
      return 0
    },
  }
  const review = (_: unknown, result: Result) => { after.push(describe(result)); return { kind: "accept" } }
  const interceptors = mode === "plain" ? [{ name: "review", after: review }] : [{ name: "rewrite",
    async around(_: unknown, next: () => Promise<Result>) {
      if (mode === "timeout") return next()
      if (mode === "replace") await next()
      return { isError: true, error: { message: "no", code: "TOOL_FAILED" }, content: [say("Error: no")],
        ...mode === "preset" ? { meta: { server: "caller" } } : {} }
    },
    after: review,
  }]
  const f = await fixture({ replies: [batch(), answer()], def: { tools: [t] }, session: { interceptors } })
  await f.run()
  const event = describe(f.events.find(e => e.type === "tool-result")?.result)
  const history = f.session.snapshot().history.entries.flatMap(({ event: row }) =>
    row.kind === "tool-result" ? [describe(row.result)] : [])
  return { values, after, event, history }
}

async function recovered(mode: "own" | "repair" | "throws" | "propagate") {
  const trace: unknown[] = []
  const failing = { ...tool(), execute() { throw new Error("failed") },
    meta(value: unknown, args: unknown) {
      trace.push(["meta", value ?? null, args])
      if (mode === "throws") throw new Error("irrelevant")
      return { origin: "caller" }
    },
  }
  const interceptors = [{ name: "wrap", async around(_: unknown, next: () => Promise<Result>) {
    const result = await next()
    trace.push(["returned", describe(result)])
    if (mode === "repair") return { isError: false, value: 1, content: [say("ok")] }
    if (mode === "own") return { ...result, meta: { origin: "interceptor" } }
    return result
  } }]
  const f = await fixture({ replies: [batch(), answer()], def: { tools: [failing] }, session: { interceptors } })
  await f.run()
  return { trace, event: describe(f.events.find(e => e.type === "tool-result")?.result) }
}

async function invalidMeta() {
  const trace: string[] = []
  const slow = { ...tool(), timeoutMs: 50,
    async execute(_: unknown, { signal }: { signal: AbortSignal }) {
      await new Promise<void>(resolve => signal.addEventListener("abort", () => resolve(), { once: true }))
      return 1
    },
    meta(value: unknown) {
      trace.push(String(value))
      return { counter: 3n }
    },
  }
  const f = await fixture({ def: { tools: [slow] }, replies: [batch(), answer()] })
  const end = await f.run().then(result => result.text, error => String(error))
  return { end, trace, requests: f.model.requests.length }
}

async function together() {
  const ready = gate()
  const parallel = { ...tool(undefined, "t", true),
    async execute({ n }: { n: number }) {
      if (n === 1) await ready.passed()
      else ready.open()
      return 10 + n
    },
    meta(value: unknown, args: unknown) { return { value, args } },
  }
  const replies = [batch(call("a", "t", '{"n":1}'), call("b", "t", '{"n":2}')), answer()]
  const f = await fixture({ replies, def: { tools: [parallel] } })
  await f.run()
  return f.events.filter(event => event.type === "tool-result").map(event => Reflect.get(event.result!, "meta"))
}

async function worker() {
  const stops: string[] = [], second = gate(), released = gate()
  class Waiting extends Script {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      if (!this.requests.length) {
        this.requests.push(request)
        yield* answer("checking").slice(0, 2)
        yield* batch(say("checking"), call())
        return
      }
      if (this.requests.length === 1) {
        this.requests.push(request)
        second.open()
        await released.passed()
        yield* answer("late")
      } else yield* answer()
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Waiting([]))
  const define = (id: string) => defineAgent({
    id, instructions: "Work.", provider: "p", model: "gpt-6-luna", tools: [tool()], compaction: false,
  })
  const team = createManagedAgentTeam({ registry, lead: define("lead"), workerTemplate: define("worker"),
    delegationMode: "proactive", progressiveToolDisclosure: false,
    workerSessionOptions: { lifecycleHooks: { SubagentStop: [{
      handler(data) { stops.push(data.lastAssistantMessage) },
    }] } } })
  try {
    await team.spawn({ name: "alpha", task: "read", context: "fresh" })
    await second.passed()
    const cancelled = team.closeWorker("alpha")
    released.open()
    await cancelled
  } finally {
    released.open()
    await team.dispose()
  }
  return stops
}

async function sample() {
  return { invalid: await invalidMeta(), together: await together(), worker: await worker(),
    grant: await permission("grant"), deny: await permission("deny"),
    rewrite: await permission("rewrite"), update: await permission("update"),
    noHook: await permission("noHook"), noBroker: await permission("noBroker"),
    broker: await permission("broker"), timeout: await metadata("timeout"), skip: await metadata("skip"),
    plain: await metadata("plain"), replace: await metadata("replace"), preset: await metadata("preset"),
    own: await recovered("own"), repair: await recovered("repair"), throws: await recovered("throws"),
    propagate: await recovered("propagate") }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("notifies after permission hooks and restores failure metadata before result review", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "tool_notices.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
