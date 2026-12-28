import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { Script } from "./upgrade-fixture"

it("reports the specific memory limit after a session run and keeps the existing items", async () => {
  const rows = []
  for (const limit of [{ maxItems: 1 }, { maxItemChars: 10 }, { maxStoredChars: 20 }]) {
    const registry = new ModelRegistry()
    registry.registerAdapter(["p"], new Script([]))
    const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "x",
      memory: { autoCaptureObjective: false, maxItemChars: 20, ...limit,
        seed: [{ id: "seed", kind: "fact", content: "seed item" }] } })
    const session = agent.createSession({ registry })
    await session.run("hi")
    try {
      session.memory.remember({ id: "extra", kind: "fact", content: "more information" })
    } catch (error) {
      rows.push([(error as Error).name, (error as Error).message, session.memory.items().map(i => i.id)])
    } finally { await session.close() }
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "RangeError",
        "agent memory reached its 1-item limit",
        [
          "seed",
        ],
      ],
      [
        "RangeError",
        "agent memory item 'extra' exceeds the 10-character limit",
        [
          "seed",
        ],
      ],
      [
        "RangeError",
        "agent memory reached its 20-character limit",
        [
          "seed",
        ],
      ],
    ]
  `)
})
