import { expect, it } from "vitest"
import { ModelRegistry, defineAgent } from "@alvin0/ai-agent-sdk-core"
import { answer, Script } from "./upgrade-fixture"

it("dispatches a manual summary to its own provider with the configured generation limits", async () => {
  const primary = new Script([])
  const summary = new Script([answer("21 C")])
  const registry = new ModelRegistry()
  registry.registerAdapter(["mock"], primary)
  registry.registerAdapter(["summary"], summary)
  const agent = defineAgent({ id: "helper", instructions: "Be short.", provider: "mock", model: "m-1",
    compaction: { auto: false, summarizationProvider: "summary", summarizationModel: "abridge",
      summarizationEffort: "low", maxSummaryTokens: 777 } })
  const session = agent.createSession({ registry })
  try {
    for (let i = 0; i < 4; i++) await session.run("detail ".repeat(400))
    expect(await session.compact()).toMatchObject({ summary: "21 C" })
    expect(primary.requests).toHaveLength(4)
    expect(summary.requests).toMatchObject([{
      provider: "summary", model: "abridge", maxTokens: 777, reasoningEffort: "low", toolChoice: "none",
    }])
  } finally {
    await session.close()
  }
})
