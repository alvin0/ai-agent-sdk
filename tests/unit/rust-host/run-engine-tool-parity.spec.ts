import { applyEffects } from "../../../packages/core/src/internal/rust-host/run-effect-driver.ts"
import { exclusiveTools, toolFailures, toolHooks } from "./run-engine-reference.ts"
import { afterEach, describe, expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool, ToolError, type TurnHooks } from "@alvin0/ai-agent-sdk-core/agent"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import { runEffects } from "../../../packages/core/src/internal/rust-host/run-engine-effects.ts"
import { defineTool as defineHostTool } from "../../../packages/core/src/agent/tool/definition.ts"
import { ModelRegistry as HostRegistry } from "../../../packages/core/src/runtime/registry.ts"
import { ToolCallId as hostToolCallId } from "../../../packages/core/src/primitives/brand.ts"

const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
  AgentSessionEngine: new (config: string) => object
}
const sessionEngine = binding.AgentSessionEngine
afterEach(() => {
  binding.AgentSessionEngine = sessionEngine
})

function call(index: number, name: string, args: string): StreamChunk {
  return {
    type: "block-end", index, block: { type: "tool-call", id: ToolCallId(`tool-${index}`), name, arguments: args },
  }
}

const usage = {
  type: "usage", usage: { inputTokens: 20, outputTokens: 10, totalTokens: 30 },
} satisfies StreamChunk
const finishTools = { type: "finish", reason: { kind: "tool-calls" } } satisfies StreamChunk
const finishText = [
  { type: "text-delta", index: 5, text: "Finished" },
  { type: "text-delta", index: 5, text: " tools." },
  usage,
  { type: "finish", reason: { kind: "stop" } },
] satisfies StreamChunk[]

async function run(rounds: readonly StreamChunk[][], hooks?: TurnHooks) {
  let starts = 0
  binding.AgentSessionEngine = new Proxy(sessionEngine, {
    construct(target, args, derived) {
      starts++
      return Reflect.construct(target, args, derived)
    },
  })
  const adapters: GenerateOptions[] = []
  const timeline: string[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      const round = adapters.length
      adapters.push(request)
      yield* rounds[round] ?? []
    }
  }())
  const tool = defineTool({
    name: "lookup", description: "Read the local report.", parameters: { type: "object" },
    parse(raw) {
      const args = raw as { row: string; parallel?: true }
      timeline.push(`parse ${args.row}`)
      return args
    },
    isConcurrencySafe: args => args.parallel === true,
    async execute(args) {
      timeline.push(`begin ${args.row}`)
      await Promise.resolve()
      timeline.push(`end ${args.row}`)
      if (args.row === "missing") throw ToolError.respondToModel("record unavailable", "MISSING_ROW")
      return args.row
    },
    render: value => [{ type: "text", text: `record: ${value}` }],
    meta: value => ({ record: value ?? null }),
  })
  const session = defineAgent({
    id: "tool-probe", model: "gpt-6-luna", provider: "offline", instructions: "Read local records.",
    mode: "basic", compaction: false, tools: [tool],
  }).createSession(hooks === undefined ? { registry } : { registry, hooks })
  try {
    const { text, outcome } = await session.run("Read results.")
    expect(starts).toBe(1)
    const toolResults = adapters.flatMap(({ messages }) =>
      messages.flatMap(message => message.content.filter(block => block.type === "tool-result")))
    const providerRequests = adapters.map(({ system, messages }) => ({
      system, messages: messages.map(({ role, source, content }) => ({ role, source, content })),
    }))
    return {
      text, toolResults, timeline, providerRequests,
      termination: outcome.reason,
      turn: { steps: outcome.steps, toolCalls: outcome.toolCalls, usage: outcome.usage },
    }
  } finally {
    await session.close()
  }
}

describe("sans-IO tool parity", () => {
  it("preserves exclusive admission, publication order, and model-visible rendering", async () => {
    const rounds = [[
      call(0, "lookup", '{"row":"first","parallel":true}'),
      call(1, "lookup", '{"row":"second"}'),
      usage, finishTools,
    ], finishText]
    const { timeline, ...candidate } = await run(rounds)
    expect(candidate).toEqual(exclusiveTools)
    expect(timeline.toSorted()).toEqual([
      "begin first", "begin second", "end first", "end second", "parse first", "parse second",
    ])
    expect(timeline.indexOf("parse first")).toBeLessThan(timeline.indexOf("parse second"))
    expect(timeline.indexOf("end first")).toBeLessThan(timeline.indexOf("begin second"))
  })

  it("feeds input and callback failures back to the model", async () => {
    const rounds = [[
      call(0, "lookup", '{invalid'),
      call(1, "lookup", '{"row":"missing"}'),
      call(2, "unknown", '{}'),
      usage, finishTools,
    ], finishText]
    const candidate = await run(rounds)
    expect(candidate).toEqual(toolFailures)
  })
})


describe("sans-IO turn hooks", () => {
  it("uses committed history for beforeStep and publishes the tool batch before opening the next request", async () => {
    const rounds = [[call(0, "lookup", '{"row":"one"}'), usage, finishTools], finishText]
    const compare = async () => {
      const hookCalls: unknown[] = []
      const result = await run(rounds, {
        beforeStep(context) {
          hookCalls.push([context.step, context.turn, context.snapshot.entries.map(entry => entry.event.kind)])
          expect(context.messages[0]?.source).toMatchObject({ kind: "app", producer: "agent-task-memory" })
          return { kind: "proceed" }
        },
        afterToolBatch(calls) { hookCalls.push(calls) },
      })
      return { result, hookCalls }
    }
    expect(await compare()).toEqual(toolHooks)
  })
})

it("feeds synchronous tool completions directly to the run engine", async () => {
  const tool = defineHostTool({
    name: "sync", description: "Read a constant.", parameters: { type: "object" },
    execute: () => "ready",
  })
  const port = runEffects(new HostRegistry(), {
    provider: "offline", model: "gpt-6-luna", signal: new AbortController().signal,
  }, [tool])
  const call = { callId: hostToolCallId("local"), toolName: "sync", rawArguments: "{}" }
  try {
    const receipt = port.perform({ kind: "executeTool", id: 1, slot: 0, tool: 0, turn: 1, step: 1, call })
    expect(receipt).not.toBeInstanceOf(Promise)
    expect(receipt).toMatchObject({ kind: "tool", id: 1, result: { value: "ready" } })
  } finally {
    await port.close()
  }
})

it("keeps the packet catalog lookup on the binding's captured Reflect object", async () => {
  const tool = defineHostTool({ name: "sync", description: "Read", parameters: {}, execute: () => "ready" })
  const tools = [tool]
  const port = runEffects(new HostRegistry(), {
    provider: "offline", model: "gpt-6-luna", signal: new AbortController().signal,
  }, tools)
  const execute = (id: number) => port.perform({
    kind: "executeTool", id, slot: id, tool: 0, turn: 1, step: id,
    call: { callId: hostToolCallId("read-" + id), toolName: "sync", rawArguments: "{}" },
  })
  const original = globalThis.Reflect
  let probes = 0
  try {
    // Initialize the WASM thread-local before replacing the global.
    expect(await execute(1)).toMatchObject({ result: { value: "ready" } })
    globalThis.Reflect = Object.create(original, {
      get: { value(target: object, key: PropertyKey, receiver = target) {
        if (target === tools && key === 0) probes++
        return original.get(target, key, receiver)
      } },
    })
    const receipt = execute(2)
    globalThis.Reflect = original
    expect(await receipt).toMatchObject({ result: { value: "ready" } })
    expect(probes).toBe(0)
  } finally {
    globalThis.Reflect = original
    await port.close()
  }
})


it("launches a mixed wave in getter order and publishes one ordered batch", async () => {
  const log: string[] = []
  const signal = new AbortController().signal
  let resolve!: (value: string) => void
  const ready = new Promise<string>(done => { resolve = done })
  const make = (execute: () => string | Promise<string>) =>
    defineHostTool({ name: "read", description: "Read", parameters: {}, execute })
  const tools = [make(() => {
    log.push("first")
    tools[1] = make(() => { log.push("second"); throw new Error("broken") })
    return ready
  }), make(() => "stale"), make(() => { log.push("third"); return "done" })]
  const port = runEffects(new HostRegistry(), { provider: "offline", model: "gpt-6-luna", signal }, tools)
  const effects = tools.map((_, id) => ({
    kind: "executeTool" as const, id, slot: id, tool: id, turn: 1, step: id + 1,
    call: { callId: hostToolCallId("read-" + id), toolName: "read", get rawArguments() { log.push("args" + id); return "{}" } },
  }))
  try {
    const reply = applyEffects(signal, effects, port.perform, values => { log.push("publish"); return values })
    expect(log).toEqual(["args0", "first", "args1", "second", "args2", "third"])
    resolve("later")
    expect(await reply).toMatchObject([
      { id: 0, result: { value: "later" } },
      { id: 1, result: { error: { message: "broken" } } },
      { id: 2, result: { value: "done" } },
    ])
    expect(log.slice(6)).toEqual(["publish"])
  } finally {
    resolve("later")
    await port.close()
  }
})
