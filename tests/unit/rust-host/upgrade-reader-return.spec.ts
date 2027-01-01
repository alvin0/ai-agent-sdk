import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { Script } from "./upgrade-fixture"
import { gate } from "./team-script-fixture"

async function sample() {
  const entered = gate(), release = gate()
  let stopped = false
  class Pending extends Script {
    override async *stream(_options: GenerateOptions): AsyncGenerator<StreamChunk> {
      yield { type: "block-start", index: 0, blockType: "text" }
      yield { type: "text-delta", index: 0, text: "first" }
      entered.open()
      await release.passed()
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Pending([]))
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "Work." })
  const session = agent.createSession({ registry, runtimeLimits: { teardownTimeoutMs: 60000 } })
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] })
  try {
    const stream = session.stream("read")
    let settled = false
    const outcome = stream.result.then(() => { settled = true }, () => { settled = true })
    const reading = (async () => {
      for await (const event of stream) {
        if (event.type !== "text-delta") continue
        await entered.passed()
        break
      }
      stopped = true
    })()
    await entered.passed()
    await vi.advanceTimersByTimeAsync(29999)
    const before = { stopped, settled }
    await vi.advanceTimersByTimeAsync(1)
    const at = { stopped, settled }
    release.open()
    await vi.advanceTimersByTimeAsync(60001)
    await Promise.all([reading, outcome])
    return { before, at, stopped, settled }
  } finally {
    release.open()
    vi.useRealTimers()
    await session.close()
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("bounds iterator return independently of a longer model teardown", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "reader_return.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
