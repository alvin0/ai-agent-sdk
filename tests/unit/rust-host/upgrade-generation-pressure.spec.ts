import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { Script, answer } from "./upgrade-fixture"

async function exercise() {
  const model = new Script([answer("ok"), answer("brief"), answer("done"), answer("after")])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const agent = defineAgent({
    id: "a", instructions: "x", model: "gpt-6-luna", provider: "p", effort: "high",
    contextWindow: 8192, maxTokens: 200, memory: { autoCaptureObjective: false },
    compaction: { retainTokens: 20, maxSummaryTokens: 150 },
  })
  const session = agent.createSession({ registry })
  const triggers: string[] = []
  try {
    await session.run("one two three four five six seven eight nine ten ".repeat(200))
    const result = await session.run("again", {
      maxTokens: 7792,
      onEvent(event) {
        if (event.type === "compaction-start") triggers.push(event.trigger)
      },
    })
    await session.run("after")
    return {
      triggers, text: result.text,
      calls: model.requests.map(req => [req.maxTokens, req.reasoningEffort ?? null, req.toolChoice === "none"]),
    }
  } finally {
    await session.close()
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "generation_pressure.json"), "utf8"))
it("reserves the override for pressure and isolates the summary request", async () => {
  expect(await exercise()).toEqual(expected)
})
