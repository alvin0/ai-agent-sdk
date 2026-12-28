import { expect, it, vi } from "vitest"
import { memberIdentity } from "../../../packages/core/src/internal/rust-host/run-entropy.ts"
import { executeSteps } from "../../../packages/core/src/internal/rust-host/run-host-executor.ts"
import { flow } from "../../../packages/core/src/internal/rust-host/run-engine-session.ts"
import type { SessionState } from "../../../packages/core/src/internal/rust-host/run-leases.ts"
const finishDrive = (owner: object, state: SessionState, effects: object, signal: AbortSignal, success: object, run: () => Promise<unknown>) =>
  flow<Promise<unknown>>("finishDrive", owner, state, effects, signal, success, run)
import { effectCapabilities } from "../../../packages/core/src/internal/rust-host/run-effect-capabilities.ts"

it.each([false, true])("releases activity and preserves the last failure (teardown failure %s)", async teardown => {
  const trace: string[] = []
  const original = Object.freeze({ code: "failed" })
  const cleanup = new Error("teardown")
  const state = { active: { controller: new AbortController() }, lifecycleRun: {} } as SessionState
  const effects = { async close() {
    trace.push("close")
    expect(state.lifecycleRun).toBeUndefined()
    if (teardown) throw cleanup
  } } as Parameters<typeof finishDrive>[2]
  const result = finishDrive({} as Parameters<typeof finishDrive>[0], state, effects, new AbortController().signal,
    { lease: "unconfigured", published: "report", pending: "propagate", aborted: "report", caller: false },
    () => { trace.push("drive"); return Promise.reject(original) })
  expect(trace).toEqual(["drive"])
  await expect(result).rejects.toBe(teardown ? cleanup : original)
  expect(trace).toEqual(["drive", "close"])
  expect(state.active).toBeUndefined()
})

it("reports a failed save to Rust without a fabricated record", async () => {
  const save = vi.fn(() => Promise.reject(undefined))
  const host = effectCapabilities({ direct: { spillStore: { save } } } as unknown as Parameters<typeof effectCapabilities>[0])
  const receipt = await host.perform({kind: "spillToolOutput", id: 3, request: { text: "body", callId: "id", toolName: "read" }})
  expect(save).toHaveBeenCalledExactlyOnceWith("body", { callId: "id", toolName: "read" })
  expect(receipt).toEqual({ kind: "toolOutputSpilled", id: 3, record: undefined })
})

it("does not defer a synchronous team delivery", () => {
  const trace: string[] = []
  expect(executeSteps({ steps: ["a", "b"] }, effect => { trace.push(effect) })).toBeUndefined()
  expect(trace).toEqual(["a","b"])
})

it("rejects each zero member and model identifier independently", () => {
  let attempt = 0
  const fill = vi.spyOn(crypto, "getRandomValues").mockImplementation(bytes => {
    if (!(bytes instanceof Uint8Array) || bytes.length !== 80) throw new Error("Unexpected draw")
    for (let i = 0; i < bytes.length; i++) bytes[i] = i + 1
    const begin = [0, 16, 32, 48, 64, 72][attempt++]
    if (begin !== undefined) bytes.fill(0, begin, begin + (begin < 64 ? 16 : 8))
    return bytes
  })
  try {
    const ids = memberIdentity()
    expect(attempt).toBe(7)
    const hex = Array.from({ length: 80 }, (_, i) => (i + 1).toString(16).padStart(2, "0")).join("")
    expect([ids.runId, ids.traceId, ids.reportTraceId, ids.firstModel?.modelCallId, ids.parentSpanId, ids.firstModel?.spanId].join("")).toBe(hex)
  } finally { fill.mockRestore() }
})

it("checks lifecycle error descriptors and reads the interrupted report only after classification", async () => {
  const reads: string[] = []
  const original = Object.defineProperties(new Error("interrupted"), {
    code: { value: "LIFECYCLE_HOOK_STOP" },
    report: { get() { reads.push("report"); return {} } },
  })
  const reason = new Proxy(original, {
    getOwnPropertyDescriptor(target, key) {
      if (key === "code") reads.push("code")
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
  })
  const state = { active: { controller: new AbortController() } } as SessionState
  const effects = { async close() { reads.push("close") } } as Parameters<typeof finishDrive>[2]
  const result = finishDrive({} as Parameters<typeof finishDrive>[0], state, effects, new AbortController().signal,
    { lease: "unconfigured", published: "report", pending: "propagate", aborted: "report", caller: true },
    () => Promise.reject(reason))
  await expect(result).rejects.toThrow("interrupted")
  expect(reads).toEqual(["code", "report", "code", "close"])
})
