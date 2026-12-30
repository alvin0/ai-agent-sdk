import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createMemorySpillStore, previewForSpill, readSpillTool } from "@alvin0/ai-agent-sdk-core/agent"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const recorded = JSON.parse(readFileSync(join(dirname(parity), "spill-store.json"), "utf8")) as Record<string, unknown>
const { patterns, ...fixture } = recorded
const context = { toolName: "dump", callId: "c1" }
const payload = "A🚀β\nfoofoo\nbar\nzoox\nfoofoo"
const store = () => createMemorySpillStore({ maxEntries: 2, maxChars: 10 })

it("reads Unicode pages of an oversized entry and searches numbered lines with JavaScript syntax", async () => {
  const memory = store()
  const record = await memory.save(payload, context)
  const { locator } = record
  const tool = readSpillTool(memory, 3)
  const read = (args: object) => tool.execute(tool.parse?.({ locator, ...args }) as never, {} as never)
  const pages = [await read({ offset: 1.8 }), await read({ limit: 0 }), await read({ offset: 100 })]
  const matches = await read({ pattern: "^(foo)\\1$" })
  const one = await memory.search(locator, "(?<=zo)o", 1)
  const preview = previewForSpill(payload, 2)
  const invalid = await Promise.resolve().then(() => read({ pattern: "[" })).then(() => "", (e: Error) => e.message)
  const saved = await memory.save("second", context)
  const missing = await read({})
  expect({ record, pages, matches, one, preview, invalid, saved, missing }).toEqual(fixture)
})

it("evicts oldest first at either limit, even if the oldest entry was recently read", async () => {
  const memory = store()
  const save = (value: string) => memory.save(value, context)
  const read = (locator: string) => memory.read(locator, { offset: 0, limit: 100 })
  const first = await save("1")
  const second = await save("2")
  expect(await read(first.locator)).toMatchObject({ text: "1" })
  const third = await save("🚀".repeat(9))
  expect(await read(first.locator)).toBeUndefined()
  expect(await read(second.locator)).toMatchObject({ text: "2" })
  await save("34")
  expect(await read(second.locator)).toBeUndefined()
  expect(await read(third.locator)).toBeUndefined()
})

it("searches UTF-16 units without the unicode flag and preserves trailing empty lines", async () => {
  const memory = store()
  const { locator } = await memory.save("A🚀β\n\n", context)
  expect(await memory.search(locator, "^....$", 1)).toEqual(["1: A🚀β"])
  expect(await memory.search(locator, "^A🚀β$", 1)).toEqual(["1: A🚀β"])
  expect(await memory.search(locator, "^$", 10)).toEqual(["2: ", "3: "])
  expect(await memory.search(locator, "", 0)).toEqual([])
})

it("rejects invalid ECMAScript patterns with the recorded diagnostic", async () => {
  const memory = store()
  const { locator } = await memory.save("data", context)
  for (const [pattern, message] of Object.entries(patterns as Record<string, string>)) {
    await expect(async () => memory.search(locator, pattern, 10)).rejects.toThrow(message)
  }
})
