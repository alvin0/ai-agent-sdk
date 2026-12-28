import { expect, it } from "vitest"
import { defineAgent, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { answer, batch, fixture } from "./upgrade-fixture"

it("reads a delta before the adapter reuses it", async () => {
  const f = await fixture()
  f.model.stream = async function* (): AsyncGenerator<StreamChunk> {
    yield { type: "block-start", index: 0, blockType: "text" }
    const chunk = { type: "text-delta" as const, index: 0, text: "" }
    for (const text of ["one ", "two ", "three "]) {
      chunk.text = text
      yield chunk
    }
    yield { type: "finish", reason: { kind: "stop" } }
  }
  const result = await f.run()
  expect([result.text, ...f.events.filter(e => e.type === "text-delta").map(e => e.text)]).toMatchInlineSnapshot(`
    [
      "one two three ",
      "one ",
      "two ",
      "three ",
    ]
  `)
})

it("isolates every request's tools array", async () => {
  const f = await fixture()
  const reads: string[][] = []
  f.model.stream = async function* (request: GenerateOptions): AsyncGenerator<StreamChunk> {
    reads.push((request.tools ?? []).map(t => t.name))
    Reflect.set(request.tools!, "length", 0)
    yield* reads.length === 1 ? batch() : answer()
  }
  await f.run()
  expect(reads).toMatchInlineSnapshot(`
    [
      [
        "t",
      ],
      [
        "t",
      ],
    ]
  `)
})

it("identifies invalid adapter iterators and memory seed values", async () => {
  const f = await fixture()
  Object.assign(f.model, { stream: () => [] })
  const result = await f.run()
  if (!("outcome" in result)) throw Error("missing outcome")
  const { outcome } = result
  expect(outcome.reason.kind === "error" && outcome.reason.failure.message).toMatch(/dispatch.*asyncIterator/)
  expect(() => defineAgent({ id: "x", provider: "p", model: "gpt-6-luna", instructions: "test",
    memory: { seed: {} as never } }))
    .toThrowErrorMatchingInlineSnapshot(`[TypeError: ((intermediate value) ?? []) is not iterable]`)
})

it("isolates parameter objects and schema descriptions across requests", async () => {
  const f = await fixture()
  const rows: unknown[] = []
  let previous: unknown
  f.model.stream = async function* (request: GenerateOptions): AsyncGenerator<StreamChunk> {
    const schema = request.tools?.[0]
    if (!schema || !("parameters" in schema)) throw Error("expected parameters")
    rows.push([schema.description, Object.getPrototypeOf(schema.parameters) === Object.prototype,
      Object.isFrozen(schema.parameters), previous === schema.parameters])
    previous = schema.parameters
    Reflect.set(schema, "description", "modified")
    yield* rows.length === 1 ? batch() : answer()
  }
  await f.run()
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "t",
        true,
        true,
        false,
      ],
      [
        "t",
        true,
        true,
        false,
      ],
    ]
  `)
})
