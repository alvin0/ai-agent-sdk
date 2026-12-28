import { expect, it, vi } from "vitest"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import type { TeamEngine } from "../../../packages/core/src/internal/rust-host/run-ports.ts"
import { lifecycleInstance, performLifecycleWave } from "../../../packages/core/src/internal/rust-host/run-lifecycle-wave.ts"

const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
  TeamSessionEngine: new () => TeamEngine
  RunArgumentLeases: new () => {
    acquire(slot: number): number
    current(slot: number): number | null | undefined
    retire(slot: number, revision?: number): Iterable<number>
    free?(): void
  }
}

it("retires only the argument revisions owned by the detached tool", () => {
  const book = new runtime.RunArgumentLeases()
  try {
    const original = book.acquire(5)
    expect(original).toBe(0)
    expect(book.current(5)).toBe(original)
    const unrelated = book.acquire(8)
    const last = book.acquire(5)
    const replacement = book.acquire(5)
    expect([...book.retire(8, last)]).toEqual([])
    expect([...book.retire(5, last)]).toEqual([last, original])
    expect([...book.retire(5, last)]).toEqual([])
    expect(book.current(5)).toBe(replacement)
    expect([...book.retire(5)]).toEqual([replacement])
    expect(book.current(5) == null).toBe(true)
    expect([...book.retire(8)]).toEqual([unrelated])
  } finally { book.free?.() }
})

it("holds occupancy before a member command is submitted and releases it before reuse", () => {
  const team = new runtime.TeamSessionEngine()
  try {
    expect(team.driveBusy()).toBe(false)
    expect(team.acquireDrive(7)).toBe(true)
    expect(team.acquireDrive(7)).toBe(false)
    expect(team.driveBusy()).toBe(true)
    expect(team.driveBusy(7)).toBe(true)
    expect(team.driveBusy(8)).toBe(false)
    team.releaseDrive(7)
    expect(team.driveBusy()).toBe(false)
    expect(team.acquireDrive(7)).toBe(true)
    team.releaseDrive(7)
  } finally { team.free?.() }
})

it("aborts callback scope before discarding receipts and ignores late completions", () => {
  const registration = lifecycleInstance({ callbacks: [], metadata: [["Stop", undefined, true, undefined, 100, null]] })
  const receipt = { id: 0, result: { kind: "returned", output: {} } } as const
  registration.completeBackground(receipt)
  const during = vi.fn(() => {
    expect(registration.drain()).toEqual([receipt])
    registration.completeBackground(receipt)
  })
  registration.signal!.addEventListener("abort", during)
  registration.close()
  registration.close()
  expect(during).toHaveBeenCalledTimes(1)
  registration.completeBackground(receipt)
  expect(registration.drain()).toBeUndefined()
})

it("clears the timer and detaches the abort listener before returning a cancelled receipt", async () => {
  vi.useFakeTimers()
  const parent = new AbortController()
  const order: string[] = []
  const clear = globalThis.clearTimeout
  vi.spyOn(globalThis, "clearTimeout").mockImplementation((timer) => { order.push("timer"); clear(timer) })
  try {
    const handler = ({ signal }: { signal: AbortSignal }) => {
      order.push("invoke")
      const remove = signal.removeEventListener.bind(signal)
      vi.spyOn(signal, "removeEventListener").mockImplementation((type, fn, options) => {
        order.push("listener")
        remove(type, fn, options)
      })
      return new Promise<never>(() => {})
    }
    const operation = performLifecycleWave([{ handler }], {
      wave: { event: "Stop", handlers: [{ fields: [], id: 0, timeoutMs: 100, background: false, matchRegex: false }] },
      payload: {} as Parameters<typeof performLifecycleWave>[1]["payload"],
      foreground: parent.signal, background: new AbortController().signal,
      retain: () => 0, completeBackground: () => {},
    })
    expect(order).toEqual(["invoke"])
    parent.abort(new Error("cancel"))
    const result = await operation
    expect(result.receipts[0]?.result).toMatchObject({ kind: "observed", aborted: true, timedOut: false, threw: false })
    expect(order).toEqual(["invoke", "timer", "listener"])
    expect(vi.getTimerCount()).toBe(0)
  } finally {
    vi.restoreAllMocks()
    vi.useRealTimers()
  }
})

it("reports the actual callback return during foreground teardown, even after abort", async () => {
  const controller = new AbortController()
  const handlers = [{ id: 0, fields: [], background: false, matchRegex: false, timeoutMs: 500 }]
  let finish!: () => void
  const pending = new Promise<void>(resolve => { finish = resolve })
  const result = performLifecycleWave([{ handler: () => pending }], {
    wave: { event: "Stop", handlers },
    payload: {} as Parameters<typeof performLifecycleWave>[1]["payload"],
    foreground: controller.signal, background: undefined, awaitForegroundTeardown: true,
    retain: () => 0, completeBackground: () => {},
  })
  controller.abort()
  await Promise.resolve()
  finish()
  expect((await result).receipts[0]?.result).toMatchObject({
    kind: "observed", returned: true, threw: false, aborted: true, timedOut: false,
  })
})

it("returns unmatched regex IDs and raw failures in registration order", async () => {
  const skipped = vi.fn()
  const handlers = [0, 1].map(id => ({ id, fields: [], background: false, matchRegex: true, timeoutMs: 500 }))
  const result = await performLifecycleWave([
    { matcher: /skip/, handler: skipped },
    { matcher: /shell/g, handler() { throw new Error("hook failed") } },
  ], {
    wave: { event: "PreToolUse", subject: "shell", handlers },
    payload: {} as Parameters<typeof performLifecycleWave>[1]["payload"],
    foreground: new AbortController().signal, background: undefined,
    retain: () => 0, completeBackground: () => {},
  })
  expect(skipped).not.toHaveBeenCalled()
  expect(result.unmatched).toEqual([0])
  expect(result.receipts).toMatchObject([{ id: 1, result: { kind: "observed", returned: false, threw: true } }])
})

it("copies the full wave before invocation and preserves signed zero and opaque update identity", async () => {
  const seen: unknown[] = []
  const held: unknown[] = []
  const token = Symbol("token")
  const update = { a: -0, b: token, c: new Date(0) }
  const handlers = [0, 1].map(id => ({ id, fields: ["updatedArgs"], background: false, matchRegex: false, timeoutMs: 500 }))
  const payload = { nested: { value: 1 } }
  const result = performLifecycleWave([
    { handler(input) {
      const { nested } = input as unknown as typeof payload
      seen.push(nested.value)
      nested.value = 2
      return { updatedArgs: update } as never
    } },
    { handler(input) { seen.push((input as unknown as typeof payload).nested.value) } },
  ], {
    wave: { event: "PreToolUse", handlers },
    payload: payload as unknown as Parameters<typeof performLifecycleWave>[1]["payload"],
    foreground: new AbortController().signal, background: undefined,
    retain: value => held.push(value) - 1, completeBackground: () => {},
  })
  expect(seen).toEqual([1, 1])
  expect(result).not.toBeInstanceOf(Promise)
  expect((await result).receipts[0]?.result).toMatchObject({ output: { updatedArgs: {
    handle: 0, shape: { entries: {
      a: { kind: "number", value: "-0" }, b: { kind: "opaque", handle: 1 }, c: { kind: "date", value: "0" },
    } },
  } } })
  expect(held[0]).toBe(update)
  expect(held[1]).toBe(token)
})
