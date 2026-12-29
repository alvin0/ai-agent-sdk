import { expect, it } from "vitest"
import { defineAgent, ModelAdapter, ModelRegistry, type GenerateOptions, type ModelInvocationContext,
  type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call } from "./upgrade-fixture"

const config = { provider: "fixture", model: "gpt-6-luna" }

class Live extends ModelAdapter {
  constructor(readonly log: string[]) { super() }
  override async resolveModel(provider: string, id: string) {
    this.log.push("resolve")
    return { provider, id, name: id, context: { contextWindow: 100_000 } }
  }

  override async *stream(_input: GenerateOptions, context?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
    this.log.push(`stream:${context?.agentId ?? "-"}`)
    yield* answer()
  }
}

it("binds adapter context at prepare and reads the stream method when dispatched", async () => {
  const log: string[] = []
  const live = new Live(log)
  const { provider, model } = config
  const prepared = live.prepareCall(provider, model, undefined, { agentId: "original" })
  log.push("returned")
  const bound = await prepared
  const prior = live.stream
  live.stream = function (input, context) {
    log.push(this === live ? "bound" : "lost")
    return prior.call(this, input, context)
  }
  for (const context of [undefined, { agentId: "replacement" }]) {
    const chunks = []
    for await (const chunk of bound.stream({ ...config, messages: [] }, context)) chunks.push(chunk)
    expect(chunks).toEqual(answer())
  }
  expect(log).toEqual(["resolve", "returned", "bound", "stream:original", "bound", "stream:replacement"])
})

it("rejects with the caller object when resolution throws before returning a promise", async () => {
  const registry = new ModelRegistry()
  const failure = Object.freeze({ tag: "adapter" })
  const live = new Live([])
  live.resolveModel = () => { throw failure }
  registry.registerAdapter([config.provider], live)
  await expect(registry.resolveModelInfo(config.provider, config.model)).rejects.toBe(failure)
  await expect(live.prepareCall(config.provider, config.model)).rejects.toBe(failure)
})

it("calls custom prepare and resolve in order across three turns of four tools", async () => {
  const log: string[] = []
  let steps = 0
  class Custom extends Live {
    override prepareCall(...params: Parameters<ModelAdapter["prepareCall"]>) {
      log.push("prepare")
      return super.prepareCall(...params)
    }
    override async *stream(): AsyncGenerator<StreamChunk> {
      log.push("stream")
      const id = steps++
      yield* id % 2 ? answer() : batch(...[0, 1, 2, 3].map(i => call(`c${id}-${i}`)))
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter([config.provider], new Custom(log))
  const tool = defineTool({ name: "t", description: "test", parameters: { type: "object" },
    execute() { log.push("tool"); return "ok" } })
  const agent = defineAgent({ id: "agent", instructions: "test", ...config, tools: [tool] })
  const session = agent.createSession({ registry })
  try {
    for (let i = 0; i < 3; i++) expect((await session.run("go")).text).toBe("ok")
  } finally { await session.close() }
  const start = "prepare resolve stream tool tool tool tool"
  const end = "prepare resolve stream"
  expect(log.join(" ")).toBe([start, "resolve", end, start, end, start, end].join(" "))
})

it("retains a prepared registration through disposal and observes the new route at the next call", async () => {
  const old: string[] = []
  const fresh: string[] = []
  const registry = new ModelRegistry()
  const release = registry.registerAdapter([config.provider], new Live(old))
  const prepared = registry.prepareCall(config)
  release()
  await expect(registry.resolveModelInfo(config.provider, config.model)).rejects.toMatchObject({
    code: "NO_ADAPTER", message: 'no adapter registered for provider route "fixture"',
  })
  registry.registerAdapter([config.provider], new Live(fresh))
  for (const bound of [await prepared, await registry.prepareCall(config)]) {
    const chunks = []
    for await (const chunk of bound.stream({ ...bound.config, messages: [] })) chunks.push(chunk)
    expect(chunks).toEqual(answer())
  }
  expect([old, fresh]).toEqual([["resolve", "stream:-"], ["resolve", "stream:-"]])
})

it("keeps distinct code units and references in invalid route lookups", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter([config.provider], new Live([]))
  for (const key of ["\uD800", "\0bad", { toString: () => config.provider }]) {
    await expect(registry.resolveModelInfo(key as string, config.model)).rejects.toMatchObject({
      code: "NO_ADAPTER", message: `no adapter registered for provider route "${key}"`,
    })
  }
})
