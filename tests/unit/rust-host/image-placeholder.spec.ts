import { setFlagsFromString } from "node:v8"
import { runInNewContext } from "node:vm"
import { describe, expect, it } from "vitest"
import {
  ModelAdapter, ModelRegistry, createUserMessage, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { History, defineAgent } from "../../../packages/core/src/agent/index.ts"
import type { Options } from "./callback-fixture.ts"

// An application can write the text for an image that a request leaves out.
class Reader extends ModelAdapter {
  readonly requests: string[] = []

  override async *stream(input: { messages: readonly { content: readonly { type: string; text?: string }[] }[] }):
    AsyncGenerator<StreamChunk> {
    this.requests.push(input.messages.slice(1).flatMap(message =>
      message.content.map(block => block.text ?? block.type)).join(" "))
    yield { type: "text-delta", index: 0, text: "ok" }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

const image = { type: "image", source: { kind: "base64", mediaType: "image/png", data: "Z".repeat(80) } } as const
const input = (name: string, count: number) => createUserMessage({
  source: { kind: "user" },
  content: [...Array.from({ length: count }, () => ({ ...image })), { type: "text", text: name }],
})

function open(options: Options) {
  const registry = new ModelRegistry()
  const model = new Reader()
  registry.registerAdapter(["offline"], model)
  const session = defineAgent({
    id: "images", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
  }).createSession({ registry, ...options } as never)
  return { model, session }
}

function counting(retention: Options) {
  let count = 0
  return { ...retention, placeholder: () => `<${++count}>` }
}

describe("the placeholder of an application", () => {
  it.each(["keep", "drop-pruned"])("writes one text for each of some equal images with %s", async persist => {
    const { model, session } = open({ imageRetention: counting({ keepLatest: 1, persist }) })
    for (const name of ["a", "b", "c"]) await session.run(input(name, 2))
    expect(model.requests).toEqual([
      "<1> image a", "<1> <2> a ok <3> image b", "<1> <2> a ok <3> <4> b ok <5> image c",
    ])
    await session.close()
  })

  it("does not keep a History that it can reach", async () => {
    setFlagsFromString("--expose-gc")
    const collect = runInNewContext("gc") as () => void
    let released = 0
    const registry = new FinalizationRegistry(() => { released += 1 })
    const use = async () => {
      const history = new History()
      registry.register(history, undefined)
      history.configureImageRetention({ keepLatest: 0, placeholder: () => String(history.generation()) })
      await open({ history }).session.run(input("a", 1))
    }
    for (let index = 0; index < 4; index++) await use()
    for (let index = 0; index < 100 && released < 4; index++) {
      collect()
      await new Promise(resolve => { setTimeout(resolve, 5) })
    }
    expect(released).toBe(4)
  })
})
