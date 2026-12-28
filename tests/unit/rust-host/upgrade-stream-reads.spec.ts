import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { Script, round, say } from "./upgrade-fixture"

async function collect(outcome: "ok" | "fail" | "abort") {
  const controller = new AbortController()
  const events: string[] = []
  const reads: string[] = []
  class Reader extends Script {
    override async *stream(): AsyncGenerator<StreamChunk> {
      try {
        for (const text of "abcdef") {
          reads.push(text)
          if (text === "f" && outcome === "fail") throw new Error("read failed")
          if (text === "f" && outcome === "abort") controller.abort(new Error("read aborted"))
          yield { type: "text-delta", index: 0, text }
        }
        yield* round([say("abcdef")])
      } finally {
        reads.push("done")
      }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Reader([]))
  const agent = defineAgent({ id: "a", instructions: "Answer.", provider: "p", model: "gpt-6-luna" })
  const session = agent.createSession({ registry })
  const stream = session.stream("hi", { signal: controller.signal })
  try {
    for await (const event of stream) {
      if (event.type === "text-delta") events.push(event.text + "/" + Object.isFrozen(event))
    }
    await stream.result
  } catch (cause) {
    events.push((cause as Error).message)
  } finally {
    await session.close()
  }
  return [reads.join(" "), events.join(" ")]
}

it("settles a sequence of single reads on completion, a rejected read and cancellation", async () => {
  expect([await collect("ok"), await collect("fail"), await collect("abort")]).toMatchInlineSnapshot(`
    [
      [
        "a b c d e f done",
        "a/true b/true c/true d/true e/true f/true",
      ],
      [
        "a b c d e f done",
        "a/true b/true c/true d/true e/true",
      ],
      [
        "a b c d e f done",
        "a/true b/true c/true d/true e/true read aborted",
      ],
    ]
  `)
})

it("retains the yielded block while the adapter resumes but captures the chunk index", async () => {
  class Mutable extends Script {
    override async *stream(): AsyncGenerator<StreamChunk> {
      const block = { type: "text" as const, text: "first" }
      const chunk = { type: "block-end" as const, index: 0, block }
      yield chunk
      block.text = "second"
      chunk.index = 9
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Mutable([]))
  const agent = defineAgent({ id: "a", instructions: "Answer.", provider: "p", model: "gpt-6-luna" })
  const session = agent.createSession({ registry })
  try {
    const stream = session.stream("hi")
    const text: string[] = []
    for await (const event of stream) if (event.type === "assistant-text") text.push(event.text)
    expect([text, (await stream.result).text]).toMatchInlineSnapshot(`
      [
        [
          "second",
        ],
        "second",
      ]
    `)
  } finally { await session.close() }
})

it("accepts runs of reasoning, image and argument chunks without an event reader", async () => {
  const rows = []
  for (const kind of ["reasoning", "image", "tool"] as const) {
    const deltas = Array.from({ length: 64 }, (_, index) => {
      if (kind === "reasoning") return { type: "reasoning-delta", index: 0, text: "x" }
      if (kind === "image") {
        return { type: "image-delta", index: 0, itemId: "i", data: "eA==", mediaType: "image/png" }
      }
      return { type: "tool-call-delta", index: 0, id: "c", name: "test", argumentsDelta: index ? "1" : '{"a":1' }
    })
    const chunks = [...deltas, { type: "block-end", index: 1, block: say("ok") },
      { type: "finish", reason: { kind: "stop" } }] as StreamChunk[]
    const registry = new ModelRegistry()
    registry.registerAdapter(["p"], new Script([chunks]))
    const agent = defineAgent({ id: "a", instructions: "Answer.", provider: "p", model: "gpt-6-luna", maxTurns: 1 })
    const session = agent.createSession({ registry })
    try { rows.push([kind, (await session.run("hello")).text]) } finally { await session.close() }
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "reasoning",
        "ok",
      ],
      [
        "image",
        "ok",
      ],
      [
        "tool",
        "",
      ],
    ]
  `)
})
