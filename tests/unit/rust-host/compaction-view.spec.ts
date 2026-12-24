import { describe, expect, it } from "vitest"
import {
  ModelAdapter, ModelRegistry, ToolCallId, createUserMessage, type GenerateOptions, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { defineAgent, defineTool } from "../../../packages/core/src/agent/index.ts"
import type { Options } from "./callback-fixture.ts"

type Answer = { call: true } | { text: string }

// What compaction measures and sends is what the next request would send.
class Recorder extends ModelAdapter {
  readonly requests: GenerateOptions[] = []
  readonly answers: Answer[]

  constructor(answers: Answer[]) {
    super()
    this.answers = answers
  }

  override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
    this.requests.push(input)
    const answer = this.answers.shift() ?? { text: "Done" }
    if ("call" in answer) {
      const id = ToolCallId(`call-${this.requests.length}`)
      yield { type: "block-end", index: 0, block: { type: "tool-call", id, name: "check", arguments: "{}" } }
    } else {
      yield { type: "text-delta", index: 0, text: answer.text }
    }
    yield { type: "finish", reason: { kind: "call" in answer ? "tool-calls" : "stop" } }
  }
}

const check = defineTool({ name: "check", description: "Check.", parameters: { type: "object" }, execute: () => "ok" })
const image = (name: string) => createUserMessage({
  source: { kind: "user" },
  content: [
    { type: "image", source: { kind: "base64", mediaType: "image/png", data: "Z".repeat(400) } },
    { type: "text", text: `${name} ${"word ".repeat(60)}` },
  ],
})

function open(define: Options, options: Options, answers: Answer[] = []) {
  const registry = new ModelRegistry()
  const model = new Recorder(answers)
  registry.registerAdapter(["offline"], model)
  const agent = defineAgent({
    id: "view", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.",
    compaction: { auto: false, maxInputTokens: 4_000, retainRatio: 0.1 }, ...define,
  } as never)
  return { model, session: agent.createSession({ registry, tools: [check], ...options } as never) }
}

const pressure = { auto: true, maxInputTokens: 300, thresholdRatio: 0.5, retainRatio: 0.2 }
const texts = (request: GenerateOptions | undefined) => (request?.messages ?? []).flatMap(message =>
  message.content.map(block => block.type === "text" ? block.text : block.type))
const offers = (request: GenerateOptions | undefined) => (request?.tools ?? []).map(tool => tool.name)

describe("a compaction", () => {
  it("offers the native tools of the agent in its summary request", async () => {
    const nativeTools = [{ type: "web_search", name: "web_search" }]
    const { model, session } = open({ nativeTools }, {})
    await session.run(image("one"))
    await session.run(image("two"))
    expect(await session.compact()).not.toBeNull()
    expect(offers(model.requests[2])).toEqual(["check", "web_search"])
    await session.close()
  })

  it("sees the images that a request keeps, with the text of the application", async () => {
    const imageRetention = { keepLatest: 1, placeholder: () => "[gone]" }
    const { model, session } = open({}, { imageRetention })
    for (const name of ["one", "two", "three"]) await session.run(image(name))
    const kept = await session.compact()
    expect(texts(model.requests[3]).some(text => text.startsWith("[gone]"))).toBe(true)
    const all = open({}, {})
    for (const name of ["one", "two", "three"]) await all.session.run(image(name))
    const full = await all.session.compact()
    expect(kept!.estimatedTokensBefore).toBeLessThan(full!.estimatedTokensBefore / 2)
    await Promise.all([session.close(), all.session.close()])
  })

  it("relieves the final answer that a budget forces", async () => {
    const { model, session } = open({ compaction: pressure, maxTurns: 1 }, {}, [
      { call: true }, { text: "Summary" }, { text: "Final" },
    ])
    expect((await session.run(image("one"))).text).toBe("Final")
    expect(model.requests.map(request => request.toolChoice)).toEqual([undefined, "none", "none"])
    expect(texts(model.requests[2]).join(" ")).toContain("Summary")
    await session.close()
  })

  it("fails when its summary exceeds a cap of the ledger, and the run goes on", async () => {
    const { model, session } = open({ compaction: pressure }, { ledgerLimits: { maxModelCalls: 1 } }, [
      { call: true }, { text: "Summary" }, { text: "Final" },
    ])
    await expect(session.run(image("one"))).rejects.toMatchObject({ code: "LEDGER_LIMIT_EXCEEDED" })
    expect(model.requests).toHaveLength(3)
    const ends = session.history.entries().flatMap(({ event }) => event.kind === "compaction-end" ? [event] : [])
    expect(ends).toMatchObject([{ status: "failed", error: "run exceeded 1 logical model calls" }])
    expect((await session.run("Next.")).text).toBe("Done")
    await session.close()
  })
})

describe("a structured answer that the completion check rejects", () => {
  it("is followed by more work and another structured answer", async () => {
    const outputFormat = { type: "json_schema", name: "answer", schema: { type: "object" } }
    const { model, session } = open({ mode: "deep", outputFormat, compaction: false }, {}, [
      { text: "Worked" }, { text: "{}" }, { text: "Worked again" }, { text: "{}" },
    ])
    await session.run("Go.")
    const formats = model.requests.slice(0, 4).map(request => request.outputFormat?.type)
    expect(formats).toEqual(["text", "json_schema", "text", "json_schema"])
    await session.close()
  })
})
