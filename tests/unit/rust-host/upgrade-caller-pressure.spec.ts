import { expect, it } from "vitest"
import { createUserMessage, defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"

class Saved extends History {
  checkpoints: number[] = []
  override appendBatch(writes: Parameters<History["appendBatch"]>[0]) {
    const rows = super.appendBatch(writes)
    for (const row of rows) if (row.event.kind === "compaction-summary") this.checkpoints.push(row.seq)
    return rows
  }
  refill() {
    for (let i = 0; i < 12; i++) {
      this.append({ kind: "user", message: createUserMessage({ source: { kind: "user" },
        content: [{ type: "text", text: "detail ".repeat(150) }] }) })
    }
  }
}

async function pressure(compactionRetries: number) {
  const history = new Saved()
  history.refill()
  const adapter = new Script([])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], adapter)
  const agent = defineAgent({ id: "helper", provider: "p", model: "gpt-6-luna", instructions: "help",
    compaction: { thresholdRatio: 0.022, retainTokens: 50, compactionRetries } })
  let posts = 0
  const session = agent.createSession({ history, registry,
    lifecycleHooks: { PostCompact: [{ handler() { posts++; history.refill() } }] } })
  try {
    await session.run("go")
    return [posts, history.checkpoints, adapter.requests.length, history.entries().length]
  } finally { await session.close() }
}

it("rechecks rows written by PostCompact up to the pressure retry limit", async () => {
  expect([await pressure(0), await pressure(2)]).toMatchInlineSnapshot(`
    [
      [
        1,
        [
          15,
        ],
        2,
        30,
      ],
      [
        3,
        [
          15,
          31,
          47,
        ],
        4,
        62,
      ],
    ]
  `)
})
