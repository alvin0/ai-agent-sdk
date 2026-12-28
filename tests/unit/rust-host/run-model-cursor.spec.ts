import { expect, it } from "vitest"
import { runModelCursor } from "../../../packages/core/src/internal/rust-host/run-model-cursor.ts"
import { deferred } from "../../../packages/core/src/internal/rust-host/executor.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"

it("settles a waiting read on close and fences the adapter's late chunk", async () => {
  const next = deferred<IteratorResult<StreamChunk>>()
  const cursor = runModelCursor({ next: () => next.promise })
  const onChunk = () => { throw new Error("A late value reached the closed read") }
  const pending = cursor.pull(3, false, onChunk)
  const reason = new Error("Run ended while the adapter was waiting")
  cursor.close(reason)
  next.resolve({ done: false, value: { type: "text-delta", index: 0, text: "late" } })
  await expect(pending).resolves.toEqual({ chunks: [], eof: true, error: { reason } })
  await expect(cursor.pull(3, false, onChunk)).resolves.toEqual({ chunks: [], eof: true, error: { reason } })
})

it("observes the same chunk before delivery and fences demand at the supplied limit", async () => {
  const first: StreamChunk = { type: "text-delta", index: 0, text: "first" }
  const failure = new Error("second read")
  const calls: unknown[] = []
  let reads = 0
  const cursor = runModelCursor({
    async next() {
      calls.push(++reads)
      if (reads === 1) return { done: false, value: first }
      throw failure
    },
  }, chunk => calls.push("observed", chunk))
  const receipt = await cursor.pull(1, false, chunk => calls.push("delivered", chunk))
  expect(receipt.chunks[0]).toStrictEqual(first)
  expect(receipt.chunks[0]).not.toBe(first)
  expect(calls[2]).toBe(first)
  expect(calls[4]).toBe(first)
  expect(calls).toEqual([1, "observed", first, "delivered", first])
  expect((await cursor.pull(1, false)).error?.reason).toBe(failure)
  expect(calls).toEqual([1, "observed", first, "delivered", first, 2])
})

it("keeps one outstanding read across a progress yield and consumes its buffered value once", async () => {
  const first: StreamChunk = { type: "text-delta", index: 0, text: "a" }
  const second: StreamChunk = { ...first, text: "b" }
  const reading = deferred<IteratorResult<StreamChunk>>()
  let count = 0
  const observed: StreamChunk[] = []
  const cursor = runModelCursor({
    next() {
      if (++count === 1) return Promise.resolve({ value: first, done: false as const })
      if (count === 2) return reading.promise
      return Promise.resolve({ value: undefined, done: true as const })
    },
  }, chunk => observed.push(chunk))
  expect(await cursor.pull(3, 1)).toEqual({ chunks: [first], eof: false })
  expect(count).toBe(2)
  reading.resolve({ value: second, done: false })
  await Promise.resolve()
  expect(observed).toEqual([first])
  expect(await cursor.pull(1, false)).toEqual({ chunks: [second], eof: false })
  expect(observed).toEqual([first, second])
  expect(count).toBe(2)
  expect(await cursor.pull(1, false)).toEqual({ chunks: [], eof: true })
  expect(count).toBe(3)
})

it("reads the chunk for observation before reading it again for the batch", async () => {
  const log: string[] = []
  const first: StreamChunk = { type: "text-delta", index: 0, text: "first" }
  const second: StreamChunk = { ...first, text: "second" }
  let reads = 0
  const cursor = runModelCursor({
    async next() {
      return {
        get done(): false { log.push("done"); return false },
        get value() { log.push("value"); return ++reads === 1 ? first : second },
      }
    },
  }, chunk => { expect(chunk).toBe(first); log.push("observe") })
  const reply = await cursor.pull(1, false, chunk => { expect(chunk).toBe(first); log.push("publish") })
  expect(log).toEqual(["done", "value", "observe", "publish", "value"])
  expect(reply.chunks[0]).toStrictEqual(second)
  expect(reply.chunks[0]).not.toBe(second)
})

it("rejects observation failures by identity and never reads the chunk again", async () => {
  const reason = {}
  let reads = 0
  const cursor = runModelCursor({
    async next() {
      return { done: false as const, get value(): StreamChunk {
        ++reads
        return { type: "text-delta", index: 0, text: "text" }
      } }
    },
  }, () => { throw reason })
  await expect(cursor.pull(3, 1)).rejects.toBe(reason)
  expect(reads).toBe(1)
})

it.each([false, true])("reads a user delta once before encoding it, extension %s", async extended => {
  const { fixture, round, say } = await import("./upgrade-fixture")
  const f = await fixture()
  const reads: string[] = []
  let count = 0
  const delta = new Proxy({
    type: "text-delta" as const, index: 0,
    get text() { reads.push("getter"); return ++count === 1 ? "A" : "B" },
    ...(extended ? { extra: 42 } : {}),
  }, {
    get(target, key, receiver) {
      reads.push("get " + String(key))
      return Reflect.get(target, key, receiver)
    },
    has(target, key) { reads.push("has " + String(key)); return Reflect.has(target, key) },
    ownKeys(target) { reads.push("keys"); return Reflect.ownKeys(target) },
    getOwnPropertyDescriptor(target, key) {
      reads.push("desc " + String(key))
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
  })
  f.model.stream = async function* (): ReturnType<typeof f.model.stream> {
    yield { type: "block-start", index: 0, blockType: "text" }
    yield { type: "text-delta", index: 0, text: "!" }
    yield delta
    yield* round([say("!A")])
  }
  await f.run()
  expect(f.events.flatMap(event => event.type === "text-delta" ? [event.text] : [])).toEqual(["!", "A"])
  expect(reads).toEqual([
    "get then", "get then", "get type", "get then", "desc type", "keys", "desc type", "get type",
    "desc index", "get index", "desc text", "get text", "getter", ...(extended ? ["desc extra", "get extra"] : []),
  ])
})
