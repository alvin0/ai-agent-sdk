import { describe, expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { createManagedAgentTeam, defineAgent, defineTool } from "../../../packages/core/src/agent/index.ts"

// The options of a caller can be objects of a class: a method or an accessor
// is then on the prototype, and a method needs its own object as `this`.
class Model extends ModelAdapter {
  readonly requests: GenerateOptions[] = []

  override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
    this.requests.push(options)
    if (this.requests.length === 1 && options.tools?.some(tool => tool.name === "check")) {
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", id: ToolCallId("call"), name: "check", arguments: "{}",
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
      return
    }
    yield { type: "text-delta", index: 0, text: "Done" }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

/** The lead starts one worker, and every other request ends with a text. */
class Spawning extends Model {
  override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
    if (this.requests.length > 0) { yield* super.stream(options); return }
    this.requests.push(options)
    yield { type: "block-end", index: 0, block: {
      type: "tool-call", id: ToolCallId("spawn"), name: "spawn_agent", arguments: '{"task":"Check."}',
    } }
    yield { type: "finish", reason: { kind: "tool-calls" } }
  }
}

const base = {
  id: "agent", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
} as const

function open(options: object = {}, definition: object = base) {
  const registry = new ModelRegistry()
  const model = new Model()
  registry.registerAdapter(["offline"], model)
  const parameters = { type: "object" }
  const check = defineTool({ name: "check", description: "Check.", parameters, execute: () => "ok" })
  const session = defineAgent(definition as never).createSession({ registry, tools: [check], ...options } as never)
  return { model, session }
}

class Counter {
  #count = 0
  get count() { return this.#count }
  beforeStep() { this.#count++ }
  handler() { this.#count++ }
}

/** An object that gives each field with an accessor of its prototype. */
function accessors(fields: Record<string, unknown>): object {
  const prototype = {}
  for (const key of Object.keys(fields)) Object.defineProperty(prototype, key, { get: () => fields[key] })
  return Object.create(prototype) as object
}

describe("options that are objects of a class", () => {
  it("runs a turn hook as a method of its object", async () => {
    const hooks = new Counter()
    const { session } = open({ hooks })
    await session.run("Go.")
    expect(hooks.count).toBe(2)
    await session.close()
  })

  it("reads the tool batch hook of a class only next to lifecycle hooks", async () => {
    class Hooks {
      batches = 0
      afterToolBatch() { this.batches++ }
    }
    for (const lifecycleHooks of [undefined, {}]) {
      const hooks = new Hooks()
      const { session } = open({ hooks, ...(lifecycleHooks && { lifecycleHooks }) })
      await session.run("Go.")
      expect(hooks.batches).toBe(lifecycleHooks ? 1 : 0)
      await session.close()
    }
  })

  it("lets a turn hook of a plain object keep its state", async () => {
    const hooks = { count: 0, beforeStep() { this.count++ } }
    const { session } = open({ hooks })
    await session.run("Go.")
    expect(hooks.count).toBe(2)
    await session.close()
  })

  it("runs a lifecycle hook as a method of its registration", async () => {
    const [stop, tool] = [new Counter(), { count: 0, matcher: "check", handler() { this.count++ } }]
    const { session } = open({ lifecycleHooks: accessors({ Stop: [stop], PreToolUse: [tool] }) })
    await session.run("Go.")
    expect([stop.count, tool.count]).toEqual([1, 1])
    await session.close()
  })

  it("reads the observer and the signal of a run from a prototype", async () => {
    const events: string[] = []
    const { session } = open()
    await session.run("Go.", accessors({ onEvent: (event: { type: string }) => { events.push(event.type) } }))
    expect(events.filter(type => type === "agent-start")).toHaveLength(1)
    const signal = AbortSignal.abort(new Error("Stopped."))
    await expect(session.run("Go.", accessors({ signal }))).rejects.toThrow()
    await session.close()
  })

  it("reads the policies of a session from a prototype", async () => {
    const calls: string[] = []
    const { session } = open({
      imageRetention: accessors({ keepLatest: 1 }),
      usagePolicy: accessors({ onMissing: "estimate", estimator: { id: "count", async estimate() {
        calls.push("estimate")
        return { inputTokens: 1, outputTokens: 1 }
      } } }),
    })
    await session.run("Go.")
    expect(calls).toEqual(["estimate", "estimate"])
    await session.close()
  })

  it("reads a definition and its changes from a prototype", async () => {
    const { model, session } = open({}, accessors({ ...base, maxTokens: 44 }))
    await session.run("Go.")
    expect(model.requests[0]?.maxTokens).toBe(44)
    await session.close()
    expect(defineAgent(base).with(accessors({ maxTokens: 45 })).maxTokens).toBe(45)
  })

  it("refuses a step of an iterator that is not an object", () => {
    const steps = (step: unknown) => ({ [Symbol.iterator]: () => ({ next: () => step }) })
    expect(() => open({ tools: steps(1) })).toThrow(new TypeError("Iterator result 1 is not an object"))
    expect(() => open({ tools: { [Symbol.iterator]: () => 1 } }))
      .toThrow(new TypeError("Result of the Symbol.iterator method is not an object"))
  })
})

describe("team options that are objects of a class", () => {
  function team(options: object) {
    const registry = new ModelRegistry()
    registry.registerAdapter(["offline"], new Model())
    return createManagedAgentTeam({ registry, lead: defineAgent(base), ...options } as never)
  }

  it("takes the own fields of the team options", async () => {
    const events: string[] = []
    class Options {
      readonly secret = 1
      readonly maxMessages: number
      constructor(maxMessages: number) { this.maxMessages = maxMessages }
      onEvent = (event: { type: string }) => { events.push(event.type) }
      onAgentEvent() { events.push("inherited-observer") }
    }
    const opened = team({ team: new Options(5) })
    expect((await opened.run("Go.")).text).toBe("Done")
    await opened.dispose()
    expect(events).toContain("team-timeline")
    expect(events).not.toContain("inherited-observer")
    expect(() => team({ team: new Options(0) })).toThrow(new TypeError("maxMessages must be a positive integer"))
  })

  it("reads the options of a team from a prototype", async () => {
    class Options {
      readonly events: string[] = []
      readonly registry = new ModelRegistry()
      readonly lead = defineAgent(base)
      constructor() { this.registry.registerAdapter(["offline"], new Spawning()) }
      get delegationMode() { return "proactive" as const }
      onWorkerEvent(member: string, event: { type: string }) {
        if (event.type === "agent-start") this.events.push(member)
      }
      workerSessionOptionsFactory(request: { name: string }) {
        this.events.push(`options ${request.name}`)
        return {}
      }
    }
    const options = new Options()
    const opened = createManagedAgentTeam(options)
    await opened.run("Go.")
    await opened.dispose()
    expect(options.events).toEqual(["options worker_1", "worker_1"])
  })

  it("ignores the other fields of a role", async () => {
    const role = { name: "writer", description: "Writes.", color: "blue" }
    const opened = team({ roles: [role, accessors({ name: "reader", description: "Reads." })] })
    expect((await opened.run("Go.")).text).toBe("Done")
    await opened.dispose()
  })
})
