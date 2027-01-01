import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createEmbeddingModelHandle } from "../../../packages/core/src/composition/embedding/handle.ts"
import type { EmbeddingOperationScheduler } from "../../../packages/core/src/composition/embedding/handle-types.ts"
import type { EmbeddingCacheEntry } from "../../../packages/core/src/embedding/handle.ts"
import { FakeEmbeddingAdapter } from "../../fixtures/embedding/fake-adapter.ts"

const operations: EmbeddingOperationScheduler = {
  execute: async (_, options, work) => work({
    signal: options.signal ?? new AbortController().signal,
    whenSealed: new Promise(() => {}),
    publish(commit) { commit(); return true },
    settle() {},
  }),
}

async function cancel(at: number, miss: boolean) {
  const controller = new AbortController()
  const cached = new Map<string, EmbeddingCacheEntry>()
  const adapter = new FakeEmbeddingAdapter({ dimensions: 2 })
  let reads = 0
  let armed = false
  let writes = 0
  const handle = createEmbeddingModelHandle({
    operations, adapter, options: {
      provider: "fake", model: "m", dimensions: 2,
      cache: { scope: "s", store: {
        async get(key) {
          if (armed && ++reads === at) controller.abort(new Error("stop"))
          return cached.get(key)
        },
        set(key, entry) { if (armed) writes++; cached.set(key, entry) },
      } },
    },
  })
  const purpose = "retrieval-query"
  await handle.embedMany({ purpose, values: ["a", "b"] })
  armed = true
  const values = miss ? ["a", "c"] : ["a", "b"]
  const result = await handle.embedMany({ purpose, values, signal: controller.signal })
    .then(() => "ok", (error: Error & { code?: string }) => [String(error), error.code])
  return { at, miss, reads, writes, result }
}

async function sample() {
  const rows = []
  for (const at of [1, 2, 3]) {
    for (const miss of [false, true]) rows.push(await cancel(at, miss))
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("observes cancellation during cache reads even when every vector was found", async () => {
  const data = readFileSync(join(dirname(parity), "embedding_cache_cancel.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(data))
})
