import { expect, it } from "vitest"
import { ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { runAgent, runTurn } from "@alvin0/ai-agent-sdk-core/agent"
import { direct, entries } from "./upgrade-direct-fixture"
import { sleep } from "./upgrade-fixture"

async function interrupt(entry: typeof entries[number], wait: boolean) {
  const { model, history, tools } = direct(entry)
  const registry = new ModelRegistry()
  const signal: AbortSignal[] = []
  model.stream = async function* (o: GenerateOptions): AsyncGenerator<StreamChunk> {
    if (o.signal) signal.push(o.signal)
    try {
      yield { type: "block-start", index: 0, blockType: "text" }
      yield { type: "text-delta", index: 0, text: "cut" }
      await sleep(120)
    } finally {
      if (wait) await sleep(150)
    }
  }
  registry.registerAdapter(["p"], model)
  const config = { provider: "p", model: "gpt-6-luna" }
  const run = entry === "runTurn" ? runTurn : runAgent
  const messages: unknown[] = []
  try {
    for await (const e of run({ registry, history, tools, config, teardownTimeoutMs: wait ? 15 : 2000 })) {
      if (e.type === "text-delta") break
    }
  } catch (error) {
    const { message, code, cause } = error as Error & { code: string; cause: Error }
    messages.push(code, message, cause?.message)
  }
  messages.push((signal[0]?.reason as Error)?.message)
  return messages
}

it("reports the stop reason and a producer that exceeds its teardown deadline", async () => {
  const messages = []
  for (const entry of entries) messages.push([entry, await interrupt(entry, false), await interrupt(entry, true)])
  expect(messages).toMatchInlineSnapshot(`
    [
      [
        "runTurn",
        [
          "turn event consumer stopped",
        ],
        [
          "TURN_TEARDOWN_TIMEOUT",
          "turn producer ignored cancellation for more than 15ms",
          "turn event consumer stopped",
          "turn event consumer stopped",
        ],
      ],
      [
        "runAgent",
        [
          "agent event consumer stopped",
        ],
        [
          "AGENT_TEARDOWN_TIMEOUT",
          "agent producer ignored cancellation for more than 15ms",
          "agent event consumer stopped",
          "agent event consumer stopped",
        ],
      ],
    ]
  `)
})
