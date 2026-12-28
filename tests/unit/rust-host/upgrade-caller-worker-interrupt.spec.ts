import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, History } from "@alvin0/ai-agent-sdk-core/agent"
import { round, say, Script } from "./upgrade-fixture"

async function stopWorker(history: History, stop: string) {
  const model = new Script([[
    { type: "text-delta", index: 0, text: "a" },
    { type: "text-delta", index: 0, text: "b" },
    ...round([say("ab")]),
  ]], true)
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })
  let stopping: Promise<unknown> | undefined
  const team = createManagedAgentTeam({ registry, lead: agent("l"), workerTemplate: agent("w"),
    progressUpdates: false, workerSessionOptions: { history },
    onWorkerEvent(name, e) {
      if (e.type === stop && !stopping) stopping = team.closeWorker(name)
    } })
  try {
    await team.spawn({ name: "worker", task: "go" })
    await team.whenQuiet()
    await stopping
  } finally { await team.dispose() }
  return history.messages().filter(m => m.role === "assistant")
    .flatMap(m => m.content.map(b => b.type === "text" ? b.text : b.type))
}
it("keeps a worker's partial or complete answer in the supplied history after disposal", async () => {
  class Saved extends History {
    override append(...args: Parameters<History["append"]>) { return super.append(...args) }
  }
  const observed = []
  for (const stop of ["step-start", "text-delta", "none"]) {
    observed.push([stop, await stopWorker(new History(), stop), await stopWorker(new Saved(), stop)])
  }
  expect(observed).toMatchInlineSnapshot(`
    [
      [
        "step-start",
        [],
        [],
      ],
      [
        "text-delta",
        [
          "a",
        ],
        [
          "a",
        ],
      ],
      [
        "none",
        [
          "ab",
        ],
        [
          "ab",
        ],
      ],
    ]
  `)
})
