import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  createUserMessage, ModelAdapter, ModelRegistry, defineAgent, type GenerateOptions,
} from "@alvin0/ai-agent-sdk-core"
import { answer } from "./upgrade-fixture"

function image(size: number) {
  return createUserMessage({ source: { kind: "user" }, content: [{ type: "image",
    source: { kind: "base64", mediaType: "image/png", data: "A".repeat(size) } }] })
}

async function run(keepLatest: number, inject: boolean, reject = false) {
  const registry = new ModelRegistry()
  const images: number[] = []
  registry.registerAdapter(["p"], new class extends ModelAdapter {
    override async resolveModel(provider: string, id: string) {
      return { provider, id, name: id, inputModalities: ["text" as const, "image" as const] }
    }
    override async *stream(input: GenerateOptions) {
      images.push(JSON.stringify(input.messages).split('"type":"image"').length - 1)
      if (inject && images.length === 1) session.inject(image(2800))
      yield* answer()
    }
  }())
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "x", compaction: false })
  const session = agent.createSession({ registry, imageRetention: { keepLatest, persist: "drop-pruned" },
    historyLimits: { maxBytes: 5000, maxEntryBytes: 4000 } })
  const results: unknown[] = []
  try {
    const attempts = keepLatest === 0 ? [4400] : [2800]
    if (!inject && keepLatest !== 0) attempts.push(reject ? 4400 : 2800)
    for (const size of attempts) {
      const result = await session.run(image(size)).then(
        reply => [reply.text, reply.outcome.reason.kind], error => String(error))
      results.push(result)
    }
    const original = JSON.stringify(session.snapshot()).includes("A".repeat(2800))
    return { images, results, original }
  } finally { await session.close() }
}

async function sample() {
  return { repeated: await run(1, false), queued: await run(1, true),
    tooLarge: await run(0, false), refused: await run(1, false, true) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("applies history byte limits to the retained image set", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "history_image_limits.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
