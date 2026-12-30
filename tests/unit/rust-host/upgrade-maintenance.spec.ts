import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, fail, Script, settle, usage } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const cases = JSON.parse(readFileSync(join(dirname(parity), "maintenance.json"), "utf8")) as { name: string }[]
const long = "one two three four five six seven eight nine ten ".repeat(200)
const tool = defineTool({ name: "t", description: "t", parameters: { type: "object" }, execute: () => long })

function replies(name: string, control: AbortController) {
  const summary = answer("brief")
  const error = [{ type: "usage" as const, usage }, ...fail(false, "SERVER", "broken")]
  switch (name) {
    case "overflow": return [fail(false, "CONTEXT_WINDOW_EXCEEDED", "context full"), summary, answer()]
    case "cancel": return [() => { control.abort(Error("stop")); return summary }]
    case "long": return [answer(long.repeat(3)), answer()]
    case "failure": return [error, answer()]
    case "twice": return [summary, batch(), summary, answer()]
    default: return [summary, answer()]
  }
}

function setup(name: string) {
  const control = new AbortController()
  const model = new Script([answer(), ...replies(name, control)])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const agent = defineAgent({
    id: "a", instructions: "x", model: "gpt-6-luna", provider: "p", tools: name === "twice" ? [tool] : [],
    memory: { autoCaptureObjective: false },
    compaction: { retainTokens: 20, maxInputTokens: name === "overflow" ? 100_000 : 1_000 },
  })
  return { agent, model, control, registry }
}

it.each(cases)("matches the recorded maintenance trace for $name", async row => {
  const { name } = row
  const { agent, model, control, registry } = setup(name)
  const session = agent.createSession({ registry })
  const events: string[] = []
  try {
    await session.run(long)
    const result = await settle(session.run(name === "unreachable" ? long : "again", {
      signal: control.signal,
      onEvent(event) {
        if (event.type === "compaction-start") events.push(event.trigger)
        if (event.type === "compaction-end") {
          events.push(event.status, event.backoffReason ?? "", String(event.cooldownSteps ?? ""), event.error ?? "")
        }
      },
    }))
    const { report } = result
    const calls = model.requests.slice(1).map(req => req.toolChoice === "none" ? "summary" : "main")
    const bill = report.usage.reported.totalTokens ?? null
    const restored: string[] = []
    if (name === "unreachable") {
      const saved = agent.resumeSession({ registry, snapshot: session.snapshot() })
      try {
        await saved.run("after", { onEvent(event) {
          if (event.type === "compaction-start") restored.push(event.trigger)
        } })
      } finally {
        await saved.close()
      }
    }
    expect({ name, calls, events, bill, restored, count: report.modelCalls.length, status: report.status }).toEqual(row)
  } finally {
    await session.close()
  }
})
