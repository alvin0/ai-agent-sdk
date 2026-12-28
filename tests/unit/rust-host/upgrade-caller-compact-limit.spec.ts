import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { Script, sleep } from "./upgrade-fixture"

it("keeps the coded compaction timeout when a summary ignores cancellation", async () => {
  class Slow extends Script {
    override async *stream(): AsyncGenerator<StreamChunk> {
      await sleep(300)
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Slow([]))
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "x",
    compaction: { auto: false, retainTokens: 1, summaryTimeoutMs: 30, teardownTimeoutMs: 10 } })
  const session = agent.createSession({ registry })
  session.inject("old ".repeat(500))
  session.inject("new ".repeat(500))
  let result
  try { await session.compact() }
  catch (error) {
    const { name, code, message } = error as { name: string; code: string; message: string }
    result = [name, code, message]
  } finally { await session.close() }
  expect(result).toMatchInlineSnapshot(`
    [
      "Error",
      "MODEL_TEARDOWN_TIMEOUT",
      "compaction model stream ignored cancellation for more than 10ms",
    ]
  `)
})
