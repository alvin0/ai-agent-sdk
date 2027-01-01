import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, sleep, tool } from "./upgrade-fixture"

async function sample() {
  let step = 0, delivered = 0, producedByFirstTimeout = 0
  let last: string | undefined
  const history = new Map<string, number>()
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      step++
      if (step === 500) yield* answer("complete")
      else yield* batch(call(String(step), "t", JSON.stringify({ step })))
    }
  }())
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
  const session = defineAgent({
    id: "slow", provider: "offline", model: "gpt-6-luna", mode: "basic", maxTurns: 510, maxToolCalls: 510,
    instructions: "Use tools.", compaction: false, tools: [tool()],
  }).createSession({
    registry, runtimeLimits: { observerTimeoutMs: 10 }, ledgerLimits: { maxModelCalls: 510, maxToolCalls: 510 },
    eventBufferLimits: { maxEvents: 12000 },
  })
  try {
    const run = session.run("go", {
      onEvent(event) {
        delivered++
        last = event.type
        if (delivered === 2) producedByFirstTimeout = step
        history.set(event.type, (history.get(event.type) ?? 0) + 1)
        return sleep(30)
      },
    }).then(response => response.text, error => String(error)).then(result => ({ result, at: performance.now() }))
    await vi.advanceTimersByTimeAsync(150000)
    return { step, delivered, producedByFirstTimeout, last, history: [...history], end: await run }
  } finally {
    await session.close()
    vi.useRealTimers()
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("settles a 500-step run after one bounded observer wait per queued event", async () => {
  const expected = readFileSync(join(dirname(parity), "session_observer_queue.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
}, 180000)
