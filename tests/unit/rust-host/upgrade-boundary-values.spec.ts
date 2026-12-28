import { expect, it } from "vitest"
import type { StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { accessFor, entriesWithin, orderEntries, type FileSystemEntry } from "@alvin0/ai-agent-sdk-sandbox"
import { batch, fixture, tool } from "./upgrade-fixture"

it("reads compact options from primitives, functions and arrays", async () => {
  const { session } = await fixture({ def: { compaction: false } })
  const answers: unknown[] = []
  for (const options of [1, 0, true, "x", 1n, Symbol(), null, [], () => {}]) {
    try {
      await session.compact(options as never)
      answers.push("ok")
    } catch (error) { answers.push(String(error)) }
  }
  expect(answers).toMatchInlineSnapshot(`
    [
      "ok",
      "ok",
      "ok",
      "ok",
      "ok",
      "ok",
      "TypeError: Cannot read properties of null (reading 'signal')",
      "ok",
      "ok",
    ]
  `)
})

it("consumes a section iterator once", async () => {
  let calls = 0
  const contextSections = [{ id: "s", resolve: () => ({ text: "iterated text", revision: String(++calls) }) }].values()
  const f = await fixture({ session: { contextSections } })
  await f.run()
  await f.run()
  expect([calls, ...f.model.requests.map(r => JSON.stringify(r.messages).includes("iterated text"))])
    .toMatchInlineSnapshot(`
      [
        2,
        true,
        true,
      ]
    `)
})

it("detaches object metadata into the event and history", async () => {
  const values = []
  for (const value of [new Date(0), new Map()]) {
    const f = await fixture({ replies: [batch()], def: { tools: [{ ...tool(), meta: () => value }] } })
    await f.run()
    const result = f.events.find(event => event.type === "tool-result")?.result as { meta?: unknown }
    if (!("history" in f.session)) throw new Error("expected a local session")
    const entry = f.session.history.snapshot().entries.find(e => e.event.kind === "tool-result")
    values.push([result.meta, entry?.event.kind === "tool-result" && entry.event.result.meta])
  }
  expect(values.map(pair => pair.map(value => JSON.stringify(value)))).toMatchInlineSnapshot(`
    [
      [
        ""1970-01-01T00:00:00.000Z"",
        ""1970-01-01T00:00:00.000Z"",
      ],
      [
        "{}",
        "{}",
      ],
    ]
  `)
})

it("reads the inherited payload of each chunk kind without enumerating unrelated getters", async () => {
  class Text {
    get type() { return "block-end" as const }
    get index() { return 0 }
    get block() { return { type: "text" as const, text: "from class" } }
    get usage() { throw Error("unrelated") }
  }
  const f = await fixture()
  f.model.stream = async function* (): AsyncGenerator<StreamChunk> {
    yield new Text()
    yield { type: "finish", reason: { kind: "stop" } }
  }
  expect((await f.run()).text).toMatchInlineSnapshot(`"from class"`)
})

it("keeps missing access distinct from an unmatched sandbox path", () => {
  const entries = [{ path: "/p" }, { path: "/p/q", access: "write" }] as FileSystemEntry[]
  expect([orderEntries(entries), entriesWithin("/", entries), accessFor("/p", entries, "read"),
    accessFor("/p/q", entries, "read"), accessFor("/else", entries, "read")]).toMatchInlineSnapshot(`
      [
        [
          {
            "access": undefined,
            "path": "/p",
          },
          {
            "access": "write",
            "path": "/p/q",
          },
        ],
        [
          {
            "access": undefined,
            "path": "/p",
          },
          {
            "access": "write",
            "path": "/p/q",
          },
        ],
        undefined,
        "write",
        "read",
      ]
    `)
})

it("projects only path and access onto fresh frozen sandbox entries", () => {
  const entry = { path: "/p/x", access: "read" as const, extra: true }
  const rows = [orderEntries([entry]), entriesWithin("/p", [entry])]
  expect(rows.map(([result]) => [result, entry === result, Object.isFrozen(result), Object.isFrozen(entry)]))
    .toMatchInlineSnapshot(`
      [
        [
          {
            "access": "read",
            "path": "/p/x",
          },
          false,
          true,
          false,
        ],
        [
          {
            "access": "read",
            "path": "/p/x",
          },
          false,
          true,
          false,
        ],
      ]
    `)
})
