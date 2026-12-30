import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { answer, fail, Script } from "./upgrade-fixture"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { gate } from "./team-script-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const cases = JSON.parse(readFileSync(join(dirname(parity), "team-maintenance.json"), "utf8")) as {
  member: string; trigger: string
}[]
const long = "one two three four five six seven eight nine ten ".repeat(500)

function setup(trigger: string, summary = new Script([answer("brief")])) {
  const overflow = trigger === "overflow"
  const refusal = fail(false, "CONTEXT_WINDOW_EXCEEDED", "context full")
  const primary = new Script([answer(long), ...(overflow ? [refusal] : []), answer()])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], primary)
  registry.registerAdapter(["summary"], summary)
  const define = (id: string) => defineAgent({
    id, provider: "p", model: "gpt-6-luna", instructions: "Work.", contextWindow: overflow ? 100_000 : 5_000,
    compaction: { retainTokens: 20, summarizationProvider: "summary", summarizationModel: "abridge" },
  })
  const team = createManagedAgentTeam({ registry, lead: define("lead"), workerTemplate: define("worker"),
    delegationMode: "proactive", progressiveToolDisclosure: false })
  return { team, summary }
}

it.each(cases)("reports $trigger maintenance for $member", async row => {
  const { member, trigger } = row
  const { team, summary } = setup(trigger)
  try {
    if (member === "lead") {
      await team.run("read")
      await team.run("again")
    } else {
      await team.spawn({ name: member, task: "read", context: "fresh" })
      await team.awaitWorker(member)
      await team.team.sendMessage({ from: "lead", target: member, message: "again", delivery: "wakeup" })
      await team.team.whenIdle(member)
    }
    const bill = team.snapshot().members.find(entry => entry.name === member)
    const routes = summary.requests.map(req => req.model)
    expect({ member, trigger, routes, calls: bill?.modelCalls, total: bill?.usage?.reported.totalTokens }).toEqual(row)
  } finally {
    await team.dispose()
  }
})

it("closes a running worker summary and releases the provider", async () => {
  const entered = gate()
  let released = false
  class Waiting extends Script {
    override async *stream({ signal }: GenerateOptions): AsyncGenerator<StreamChunk> {
      try {
        yield { type: "usage", usage: { inputTokens: 3, outputTokens: 2 } }
        entered.open()
        await new Promise<void>(resolve => signal?.addEventListener("abort", () => { resolve() }, { once: true }))
      } finally {
        released = true
      }
    }
  }
  const { team } = setup("pressure", new Waiting([]))
  try {
    await team.spawn({ name: "alpha", task: "read", context: "fresh" })
    await team.awaitWorker("alpha")
    await team.team.sendMessage({ from: "lead", target: "alpha", message: "again", delivery: "wakeup" })
    await entered.passed()
  } finally {
    await team.dispose()
  }
  expect(released).toBe(true)
})
