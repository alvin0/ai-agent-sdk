import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelRegistry, defineAgent, type PreparedAdapterCall } from "@alvin0/ai-agent-sdk-core"
import { answer, Script } from "./upgrade-fixture"
import { gate } from "./team-script-fixture"

const input = "detail ".repeat(400)

function setup(primary: Script, summary: Script, policy: object) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["mock"], primary)
  registry.registerAdapter(["summary"], summary)
  const agent = defineAgent({ id: "helper", instructions: "Be short.", provider: "mock", model: "gpt-6-luna",
    compaction: { maxInputTokens: 100000, retainTokens: 10, summarizationProvider: "summary",
      summarizationModel: "abridge", ...policy } })
  return agent.createSession({ registry })
}

// Separate actual metadata requests from the default adapter's call preparation.
class Primary extends Script {
  override async prepareCall(provider: string, id: string): Promise<PreparedAdapterCall> {
    return { model: { provider, id, name: id }, stream: input => this.stream(input) }
  }
}

async function calls(fail: boolean) {
  const primary = new Primary([])
  if (fail) primary.onResolve = () => { throw new Error("no catalog") }
  const summary = new Script([answer("short")])
  const session = setup(primary, summary, {})
  const trace: unknown[] = []
  try {
    for (let i = 0; i < 3; i++) {
      const reply = await session.run(input)
      trace.push([reply.text, primary.resolves, summary.resolves])
    }
    const checkpoint = await session.compact()
    trace.push([checkpoint?.summary, primary.resolves, summary.resolves])
    return trace
  } finally { await session.close() }
}

function errorDetails(e: unknown) {
  if (!(e instanceof Error)) return String(e)
  return [e.name, Reflect.get(e, "code") ?? null, e.message]
}

async function stalled(phase: "budget" | "summary" | "prepare", timeout: boolean) {
  const controller = new AbortController(), reason = new Error("cancel summary")
  const release = gate()
  let waiting = false
  function stall() {
    waiting = true
    if (!timeout) controller.abort(reason)
    return release.passed()
  }
  class Slow extends Script {
    override async resolveModel(provider: string, id: string) {
      if (phase === "summary") await stall()
      return super.resolveModel(provider, id)
    }
    override async prepareCall(...args: Parameters<Script["prepareCall"]>) {
      if (phase === "prepare") await stall()
      return super.prepareCall(...args)
    }
  }
  const primary = new Primary([])
  const session = setup(primary, new Slow([answer("short")]), { auto: false, summaryTimeoutMs: timeout ? 100 : 4000 })
  let alarm: ReturnType<typeof setTimeout> | undefined
  try {
    for (let i = 0; i < 3; i++) await session.run(input)
    if (phase === "budget") primary.resolveModel = async () => {
      await stall()
      throw new Error("late")
    }
    const work = session.compact({ signal: controller.signal }).then(
      row => row?.summary ?? null, error => [error === reason, errorDetails(error)])
    const hung = new Promise(resolve => { alarm = setTimeout(() => resolve("hung"), 800) })
    const result = await Promise.race([work, hung])
    release.open()
    await work
    const later = await session.run("later")
    return { waiting, result, later: later.text }
  } finally {
    clearTimeout(alarm)
    release.open()
    await session.close()
  }
}

async function sample() {
  return { known: await calls(false), absent: await calls(true),
    budget: await stalled("budget", false), lookup: await stalled("summary", false),
    prepare: await stalled("prepare", false), expiry: await stalled("summary", true),
    slow: await stalled("prepare", true) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("defers summary discovery, remembers a missing budget and races uncooperative providers", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "summary_lookup.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
