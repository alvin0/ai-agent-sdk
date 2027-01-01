import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { createEmbeddingModelHandle } from "../../../packages/core/src/composition/embedding/handle.ts"
import type { EmbeddingOperationScheduler } from "../../../packages/core/src/composition/embedding/handle-types.ts"
import { ModelError, MODEL_ERROR_CODES } from "../../../packages/core/src/errors/model-error.ts"
import { FakeEmbeddingAdapter } from "../../fixtures/embedding/fake-adapter.ts"
import { gate } from "./team-script-fixture"

const operations: EmbeddingOperationScheduler = {
  execute: async (_, options, work) => work({
    signal: options.signal ?? new AbortController().signal,
    whenSealed: new Promise(() => {}),
    publish(commit) { commit(); return true },
    settle() {},
  }),
}

const retryPolicy = {
  mode: "normal" as const, maxRetries: 1, retryableCodes: ["RATE_LIMIT"],
  initialDelayMs: 47, maxDelayMs: 47, jitterRatio: 0,
}

type Phase = "waiting" | "expired" | "notified"
function timer(controller: AbortController, phase: Phase) {
  const schedule = globalThis.setTimeout
  const alarm = gate()
  const cancel = () => controller.abort(new Error("caller stopped"))
  if (phase === "notified") void alarm.passed().then(cancel)
  vi.stubGlobal("setTimeout", (callback: (...args: unknown[]) => void, ms?: number, ...args: unknown[]) => {
    if (ms !== 47) return schedule(callback, ms, ...args)
    return schedule(() => {
      if (phase === "waiting") cancel()
      callback(...args)
      if (phase === "expired") cancel()
      alarm.open()
    }, ms)
  })
}

async function sample(phase: Phase) {
  const adapter = new FakeEmbeddingAdapter({ dimensions: 2 })
  const rejected = new ModelError("first attempt", MODEL_ERROR_CODES.RATE_LIMIT)
  const controller = new AbortController()
  const sends: boolean[] = []
  adapter.embedBatch = async () => {
    sends.push(controller.signal.aborted)
    throw rejected
  }
  const options = { provider: "fake", model: "m", dimensions: 2 }
  const handle = createEmbeddingModelHandle({ adapter, operations, options, retryPolicy })
  timer(controller, phase)
  try {
    await handle.embed({ purpose: "retrieval-query", value: "a", signal: controller.signal })
    throw new Error("expected a rejected batch")
  } catch (error) {
    if (!(error instanceof Error)) throw error
    const cause = error.cause === rejected ? "attempt" : String(error.cause)
    return { phase, sends, cause, message: error.message, code: Reflect.get(error, "code"),
      indexes: Reflect.get(error, "itemIndexes") }
  } finally {
    vi.unstubAllGlobals()
  }
}

it("distinguishes an interrupted embedding backoff from cancellation before dispatch", async () => {
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  const fixture = join(dirname(parity), "embedding_retry_stop.json")
  const rows = [await sample("waiting"), await sample("expired"), await sample("notified")]
  expect(rows).toEqual(JSON.parse(readFileSync(fixture, "utf8")))
})
