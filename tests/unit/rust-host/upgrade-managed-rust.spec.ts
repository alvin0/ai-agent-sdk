import { readFileSync } from "node:fs"
import { expect, it } from "vitest"
import {
  createCoreSpan, ModelRegistry, type GenerateOptions, type ObservationPort, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { gate, openScript, ScriptModel } from "./team-script-fixture.ts"

const path = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const fixture = (JSON.parse(readFileSync(path, "utf8")) as { team: Record<string, unknown> }).team
const task = (name: string) => ({ name, task: "Read " + name, context: "fresh" as const })

class Meter extends ScriptModel {
  override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
    for await (const chunk of super.stream(options)) {
      if (chunk.type === "finish") {
        yield { type: "usage", usage: { inputTokens: 5, outputTokens: 2, totalTokens: 7 } }
      }
      yield chunk
    }
  }
}

function observer(traces: Set<string>): ObservationPort {
  return {
    mode: "operational", openSpan: createCoreSpan,
    capture(event) {
      if (event.name === "sdk.agent.run" && event.phase === "start") traces.add(event.correlation.traceId)
      return { eventId: event.eventId, status: "accepted", boundary: "none", durable: false }
    },
  }
}

async function verifyIdle(team: ReturnType<typeof openScript>["team"], adapter: Meter, traces: Set<string>) {
  await team.team.sendMessage({ from: "lead", target: "alpha", message: "idle evidence", delivery: "wakeup" })
  await team.team.whenIdle("alpha")
  const alpha = team.snapshot().members.find(w => w.name === "alpha")
  expect({
    text: team.workers().find(w => w.name === "alpha")?.result?.text,
    calls: alpha?.modelCalls, tokens: alpha?.usage?.reported.totalTokens, traces: traces.size,
    message: adapter.log.at(-1)?.split(" | ").at(-1),
  }).toEqual(fixture.idle)
}

it("shares parallel admission, busy delivery and worker failure with Rust", async () => {
  const a = gate(), b = gate(), release = gate()
  const registry = new ModelRegistry(), traces = new Set<string>()
  const adapter = new Meter({
    alpha: [{ after() { a.open(); return release.passed() } }],
    beta: [{ after() { b.open(); return release.passed() }, fail: "offline" }],
  })
  registry.registerAdapter(["offline"], adapter)
  const workerSessionOptions = { observation: observer(traces) }
  const { team } = openScript({}, { registry, maxWorkers: 2, workerSessionOptions })
  try {
    await Promise.all([team.spawn(task("alpha")), team.spawn(task("beta"))])
    await Promise.all([a.passed(), b.passed()])
    const order = team.workers().map(worker => worker.name)
    const limit = await team.spawn(task("extra")).then(() => "", (e: Error) => e.message)
    expect(limit).toEqual(fixture.limit)
    await team.team.sendMessage({ from: "lead", target: "alpha", message: "new evidence", delivery: "wakeup" })
    release.open()
    await Promise.allSettled([team.awaitWorker("alpha"), team.awaitWorker("beta")])
    await team.team.whenIdle("alpha")
    const workers = team.workers()
    const answer = workers.find(w => w.name === "alpha")?.result?.text
    const failed = workers.find(w => w.status === "failed")?.name
    const message = adapter.log.find(row => row.startsWith("alpha 2:"))?.split(" | ").at(-1)
    expect({ order, message, answer, failed }).toEqual(fixture.parallel)
    await verifyIdle(team, adapter, traces)
  } finally { release.open(); await team.dispose() }
})

it("shares lead interruption during a delegated wait with Rust", async () => {
  const live = gate(), hold = gate(), token = new AbortController()
  const { team } = openScript({
    lead: [["spawn_agent", task("worker")], ["wait_agents", { targets: ["worker"] }]],
    worker: [{ after() { live.open(); return hold.passed() } }],
  }, { modelToolSurface: "lean" })
  try {
    const done = team.run("delegate", { signal: token.signal }).then(r => r.text, (e: Error) => e.message)
    await live.passed()
    token.abort(new Error("no more work"))
    expect({ reason: await done, remaining: team.workers().map(w => w.name) }).toEqual(fixture.cancel)
  } finally { hold.open(); await team.dispose() }
})

it("shares closing an outstanding worker with Rust", async () => {
  const live = gate(), hold = gate()
  const { team } = openScript({ worker: [{ after() { live.open(); return hold.passed() } }] })
  try {
    await team.spawn(task("worker"))
    await live.passed()
    const done = team.awaitWorker("worker")
    await team.closeWorker("worker")
    expect({ waiting: !!(await done), remaining: team.workers().map(w => w.name) }).toEqual(fixture.close)
  } finally { hold.open(); await team.dispose() }
})
