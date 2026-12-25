import { expect, it } from "vitest"
import { AgentSession, defineAgent } from "../../../packages/core/src/agent/index.ts"
import { ModelAdapter, ModelRegistry, type StreamChunk } from "../../../packages/core/src/index.ts"

class Adapter extends ModelAdapter {
  async * stream(): AsyncIterable<StreamChunk> {
    yield { type: "text-delta", index: 0, text: "done" }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

// AgentSession keeps the definition of the caller as it is, so its getters see each read of a turn.
it("reads the definition of the caller in a fixed order in every turn", async () => {
  const reads: string[] = []
  const source = defineAgent({ id: "x", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Read.",
    compaction: false })
  const definition = new Proxy({ ...source }, {
    get(target, key: keyof typeof source) { reads.push(key); return target[key] },
  })
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new Adapter())
  const session = new AgentSession(definition, { registry })
  await session.run("First")
  reads.length = 0
  await session.run("Second")
  expect(reads).toEqual(["nativeTools", "outputFormat", "provider", "model", "maxTokens", "contextWindow",
    "inputModalities", "effort", "toolChoice", "providerOptions", "nativeTools", "toolChoice", "id", "id", "toolChoice",
    "nativeTools"])
  await session.close()
})
