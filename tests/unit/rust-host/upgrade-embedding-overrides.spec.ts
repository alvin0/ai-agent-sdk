import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createEmbeddingModelHandle } from "../../../packages/core/src/composition/embedding/handle.ts"
import type {
  EmbeddingHandleDependencies, EmbeddingOperationScheduler,
} from "../../../packages/core/src/composition/embedding/handle-types.ts"
import { ModelError, MODEL_ERROR_CODES } from "../../../packages/core/src/errors/model-error.ts"
import { FakeEmbeddingAdapter } from "../../fixtures/embedding/fake-adapter.ts"

const operations: EmbeddingOperationScheduler = {
  execute: async (_, options, work) => work({
    signal: options.signal ?? new AbortController().signal,
    whenSealed: new Promise(() => {}),
    publish(commit) { commit(); return true },
    settle() {},
  }),
}

type Failure = "AUTH" | "RATE_LIMIT"
const policy = { mode: "normal", retryableCodes: ["RATE_LIMIT"], initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 }

async function run(retry: object, failure?: Failure, space?: object) {
  const adapter = new FakeEmbeddingAdapter({ dimensions: 2 })
  const embed = adapter.embedBatch.bind(adapter)
  let calls = 0
  adapter.embedBatch = async batch => {
    calls++
    if (failure && calls === 1) throw new ModelError("first call", MODEL_ERROR_CODES[failure])
    return embed(batch)
  }
  const retryPolicy = { ...policy, ...retry } as NonNullable<EmbeddingHandleDependencies["retryPolicy"]>
  const options = { provider: "fake", model: "m", dimensions: 2, ...space }
  try {
    const handle = createEmbeddingModelHandle({ adapter, operations, options, retryPolicy })
    await handle.embed({ purpose: "retrieval-query", value: "a" })
    return { calls, outcome: "ok" }
  } catch (error) {
    return { calls, outcome: (error as { code: string }).code }
  }
}

async function sample() {
  const unbounded = { maxRetries: Infinity }
  const immediate = { maxRetries: 1, initialDelayMs: 0, maxDelayMs: 0 }
  return {
    auth: await run(unbounded, "AUTH"),
    missing: await run({}, "RATE_LIMIT"),
    uncapped: await run(unbounded, "RATE_LIMIT"),
    always: await run({ mode: "always" }, "AUTH"),
    zero: await run(immediate),
    zeroRetry: await run(immediate, "RATE_LIMIT"),
    space: await run({ maxRetries: 1 }, undefined, { expectedSpace: null }),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("honors the adapter retry filter, attempt limit and expected embedding space", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "embedding_overrides.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
