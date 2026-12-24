import { expect, it, vi } from "vitest"
import { estimateUsage } from "../../../packages/core/src/internal/rust-host/run-usage-estimator.ts"
import { resolveContextSection } from "../../../packages/core/src/internal/rust-host/run-context-section.ts"
import { observationScope, runObservationEffects, type ObservationAction } from "../../../packages/core/src/internal/rust-host/run-observation-effects.ts"
import { performMemoryStore } from "../../../packages/core/src/internal/rust-host/run-memory-store-effect.ts"

it("keeps the original section receiver and reads validation, measurement and publication text separately", async () => {
  let reads = 0
  const section = {
    id: "one", retractionText: "removed",
    resolve() {
      expect(this).toBe(section)
      return { revision: "v1", get text() { reads++; return "🌿" } }
    },
  }
  const request = { section: 0, current: null, maxTextBytes: 3, step: 1, touches: [] }
  const signal = new AbortController().signal
  const sections = [section] as unknown as Parameters<typeof resolveContextSection>[0]
  expect(await resolveContextSection(sections, undefined, request, signal)).toEqual({ kind: "unchanged" })
  expect(reads).toBe(2)
  expect(await resolveContextSection(sections, undefined, { ...request, maxTextBytes: 4 }, signal))
    .toEqual({ kind: "set", state: { revision: "v1", text: "🌿" } })
  expect(reads).toBe(5)
})

it("rejects a store accessor without evaluating it and reports the actual dispatch", async () => {
  let touched = false
  const store = {
    async load() {
      return { get revision() { touched = true; return "rev" }, snapshot: { version: 1, items: [] } }
    },
  } as unknown as Parameters<typeof performMemoryStore>[1]
  const receipt = await performMemoryStore(
    { id: 9, key: "memory", action: "load", maxItems: 3 }, store, new AbortController().signal,
    {} as Parameters<typeof performMemoryStore>[3],
  )
  expect(touched).toBe(false)
  expect(receipt).toEqual({ kind: "memoryStoreLoaded", id: 9,
    result: { status: "failed", facts: { callerAborted: false, operationAborted: false, dispatched: true } } })
})

it("retains observer receiver and resumes in order after a failed checkpoint", async () => {
  const log: unknown[] = []
  const port = {
    checkpoint() { log.push(this); return Promise.reject(new Error("checkpoint")) },
    capture() { log.push(this); return { get status(): never { throw new Error("unreadable") } } },
  }
  const host = runObservationEffects(port as unknown as Parameters<typeof runObservationEffects>[0])
  const pending = host.dispatch([
    { kind: "capture", event: { eventId: "a" }, checkpoint: true },
    { kind: "capture", event: { eventId: "b" }, checkpoint: false },
  ] as unknown as ObservationAction[])
  expect(log).toHaveLength(1)
  expect(await pending).toMatchObject([
    { kind: "capture-failed", eventId: "a", error: { message: "checkpoint" } },
    { kind: "capture-failed", eventId: "b", error: { message: "observation receipt properties could not be read" } },
  ])
  expect(log).toHaveLength(2)
  for (const receiver of log) expect(receiver).toBe(port)
})

it("keeps observation leases independent and rejects a closed or exhausted sequence", () => {
  const a = observationScope(Number.MAX_SAFE_INTEGER, 0)
  const b = observationScope(2, 0)
  expect(a.scope.nextSequence()).toBe(Number.MAX_SAFE_INTEGER)
  expect(a.scope.nextSequence).toThrow("observation sequence exhausted")
  expect(b.scope.nextSequence()).toBe(2)
  expect(b.close()).toBe(3)
  expect(b.scope.nextSequence).toThrow("observation sequence is closed")
})

it.each(["sync", "async", "deadline"])("treats %s estimator failure as failed and closes its signal", async mode => {
  let captured: AbortSignal | undefined
  const failure = new TypeError("unavailable")
  const result = await estimateUsage({
    id: "fixture",
    estimate({ signal }) {
      captured = signal
      if (mode === "sync") throw failure
      if (mode === "async") return Promise.reject(failure)
      return new Promise<never>(() => {})
    },
  }, { report: { modelCallId: "call" }, milliseconds: 5 } as Parameters<typeof estimateUsage>[1],
  {} as Parameters<typeof estimateUsage>[2], new AbortController().signal)
  expect(result).toEqual({ modelCallId: "call", estimate: { kind: "failed" } })
  expect(captured?.reason).toBeInstanceOf(Error)
  expect(captured?.reason.message).toBe(mode === "deadline" ? "usage estimation deadline exceeded" : "usage estimation scope closed")
})

it.each([false, true])("distinguishes resolver failure from receipt failure (async %s)", async asyncResult => {
  const signal = new AbortController().signal
  const marker = new TypeError("invalid receipt")
  const request = { section: 0, current: null, get maxTextBytes(): never { throw marker }, step: 1, touches: [] }
  const run = async (resolve: () => unknown) => resolveContextSection(
    [{ resolve }] as unknown as Parameters<typeof resolveContextSection>[0], undefined, request, signal,
  )
  expect(await run(() => {
    if (asyncResult) return Promise.reject(marker)
    throw marker
  })).toEqual({ kind: "unchanged" })
  const state = { revision: "a", text: "body" }
  await expect(run(() => asyncResult ? Promise.resolve(state) : state)).rejects.toBe(marker)
})

const loadStore = (result: unknown, maxItems: number) => performMemoryStore(
  { id: 1, key: "memory", action: "load", maxItems },
  { load: () => Promise.resolve(result) } as unknown as Parameters<typeof performMemoryStore>[1],
  new AbortController().signal, {} as Parameters<typeof performMemoryStore>[3],
)

it("bounds store rows before reading indices and rejects accessors without invoking them", async () => {
  const failed = { result: { status: "failed" } }
  const item = { id: "id", kind: "note", content: "body", createdAt: "start", updatedAt: "end" }
  const result = { revision: "1", snapshot: { version: 1, items: [item] } }
  expect(await loadStore(result, 1)).toMatchObject({ result: { status: "loaded", ...result } })
  const read = vi.fn()
  result.snapshot.items = new Proxy([item], {
    getOwnPropertyDescriptor(target, key) {
      read(key)
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
  })
  expect(await loadStore(result, 0)).toMatchObject(failed)
  expect(read.mock.calls).toEqual([["length"]])
  const get = vi.fn()
  Object.defineProperty(item, "content", { get })
  expect(await loadStore(result, 1)).toMatchObject(failed)
  expect(get).not.toHaveBeenCalled()
  for (const reply of [Object.defineProperty({}, "revision", { get }), { revision: "1", [Symbol()]: 1 }]) {
    const store = { commit: () => Promise.resolve(reply) } as unknown as Parameters<typeof performMemoryStore>[1]
    const input = { snapshot: { version: 1, items: [] }, expectedRevision: null }
    expect(await performMemoryStore({ id: 1, key: "memory", action: "commit", input } as never, store,
      new AbortController().signal, {} as Parameters<typeof performMemoryStore>[3])).toMatchObject(failed)
  }
  expect(get).not.toHaveBeenCalled()
})

it("reads delivery properties once and keeps null for the missing ones", async () => {
  const reads: PropertyKey[] = []
  const port = {
    capture: () => new Proxy({}, { get(_target, key) { reads.push(key) } }),
  }
  const host = runObservationEffects(port as unknown as Parameters<typeof runObservationEffects>[0])
  const [reply] = await host.dispatch([
    { kind: "capture", event: { eventId: "a" }, checkpoint: false },
  ] as unknown as ObservationAction[])
  expect(reads).toEqual(["eventId", "status", "durable", "boundary", "reason"])
  expect(reply).toMatchObject({ kind: "capture", eventId: "a",
    receipt: { eventId: null, status: null, durable: null, boundary: null } })
})

it("stops at the first invalid usage counter and keeps absent counters absent", async () => {
  const estimate = (value: unknown) => estimateUsage({ id: "fixture", estimate: () => value as never },
    { report: { modelCallId: "call" }, milliseconds: 1000 } as Parameters<typeof estimateUsage>[1],
    {} as Parameters<typeof estimateUsage>[2], new AbortController().signal)
  const later = vi.fn()
  const invalid = Object.defineProperty({ inputTokens: 2, outputTokens: Infinity }, "totalTokens", { get: later })
  expect(await estimate(invalid))
    .toEqual({ modelCallId: "call", estimate: { kind: "failed" } })
  expect(later).not.toHaveBeenCalled()
  const { estimate: counted } = await estimate({ totalTokens: 2 }) as { estimate: { counters: object } }
  expect(Reflect.ownKeys(counted.counters)).toEqual(["totalTokens"])
})
