import { describe, expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { History, defineAgent, defineTool, type AgentRunError } from "../../../packages/core/src/agent/index.ts"
import { run, type Options } from "./callback-fixture.ts"
import { openTeam } from "./callback-team-fixture.ts"

// Options that the TypeScript implementation accepted, and its errors for the
// others.
class Rounds extends ModelAdapter {
  readonly calls: readonly number[]
  attempts = 0

  constructor(calls: readonly number[]) {
    super()
    this.calls = calls
  }

  override async *stream(): AsyncGenerator<StreamChunk> {
    const count = this.calls[this.attempts++] ?? 0
    for (let index = 0; index < count; index++) {
      const id = ToolCallId(`call-${this.attempts}-${index}`)
      yield { type: "block-end", index, block: { type: "tool-call", id, name: "check", arguments: "{}" } }
    }
    if (count === 0) yield { type: "text-delta", index: 0, text: "Done" }
    yield { type: "usage", usage: { inputTokens: 5, outputTokens: 2 } }
    yield { type: "finish", reason: { kind: count === 0 ? "stop" : "tool-calls" } }
  }
}

function open(options: Options, calls: readonly number[]) {
  const registry = new ModelRegistry()
  const model = new Rounds(calls)
  registry.registerAdapter(["offline"], model)
  const check = defineTool({
    name: "check", description: "Check.", parameters: { type: "object" }, execute: () => "ok",
  })
  const session = defineAgent({
    id: "limits", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
  }).createSession({ registry, tools: [check], ...options } as never)
  return { session, model }
}

const failure = async (work: Promise<unknown>) =>
  await work.then(() => undefined, (error: unknown) => error as AgentRunError)
const fault = (error: unknown) => `${(error as Error).name}: ${(error as Error).message}`

describe("the caps of the run ledger", () => {
  it.each([
    [{ maxModelCalls: 1 }, [1], "run exceeded 1 logical model calls", 1],
    [{ maxToolCalls: 1 }, [1, 1], "run exceeded 1 tool calls", 2],
    [{ maxSerializedBytes: 1 }, [1], "run ledger exceeded 1 serialized bytes", 0],
  ])("ends a run that needs more than %j", async (ledgerLimits, calls, message, reported) => {
    const { session } = open({ ledgerLimits }, calls)
    const error = await failure(session.run("Go."))
    const code = "LEDGER_LIMIT_EXCEEDED"
    expect(error).toMatchObject({ name: "AgentRunError", code, message, cause: { code, message } })
    expect(error?.report.modelCalls).toHaveLength(reported)
    await session.close()
  })

  it.each([
    [{ maxSerializedBytes: 1 }, [1], [], []],
    [{ maxModelCalls: 1 }, [1], ["agent-start", "turn-start", "step-start"], ["StopFailure"]],
    [{ maxToolCalls: 1 }, [1, 1], ["agent-start", "turn-start", "step-start"], []],
  ])("publishes nothing after the refusal of %j", async (ledgerLimits, calls, first, heard) => {
    const hooks: string[] = []
    const lifecycleHooks = { StopFailure: [{ handler: () => { hooks.push("StopFailure") } }] }
    const { session } = open({ ledgerLimits, lifecycleHooks }, calls)
    const events: string[] = []
    const work = session.run("Go.", { onEvent: event => { events.push(event.type) } })
    expect(await failure(work)).toMatchObject({ code: "LEDGER_LIMIT_EXCEEDED" })
    const steps = events.filter(type => /^(agent|turn|step)-/.test(type))
    expect(steps.slice(0, 3)).toEqual(first)
    expect(steps).not.toContain("turn-end")
    expect(steps).not.toContain("agent-end")
    expect(hooks).toEqual(heard)
    await session.close()
  })

  it("counts each run on its own and keeps the session usable", async () => {
    const { session, model } = open({ ledgerLimits: { maxModelCalls: 2, maxToolCalls: 1 } }, [1, 0, 2, 0, 1, 0])
    expect((await session.run("One.")).text).toBe("Done")
    expect(await failure(session.run("Two."))).toMatchObject({ message: "run exceeded 1 tool calls" })
    model.attempts = 4
    expect((await session.run("Three.")).text).toBe("Done")
    await session.close()
  })

  it.each([
    {}, { maxModelCalls: "auto", maxAttemptsPerCall: 1, maxToolCalls: 1, maxSerializedBytes: 100_000 }, { later: 1 },
  ])(
    "lets a run finish within %j", async ledgerLimits => {
      expect(await run({ ledgerLimits })).toMatchObject({ kind: "completed", attempts: 2 })
    })
})

describe("options of a session", () => {
  const estimator = { id: "local", estimate: async () => ({ inputTokens: 1, outputTokens: 1 }) }
  it.each([
    [{ ledgerLimits: { maxToolCalls: 0 } }, "RangeError: maxToolCalls must be a positive safe integer"],
    [{ ledgerLimits: { maxModelCalls: 1.5 }, usagePolicy: { onMissing: "x" } },
      "RangeError: maxModelCalls must be a positive safe integer"],
    [{ usagePolicy: { onMissing: "ignore" } }, "TypeError: usage policy onMissing is invalid"],
    [{ usagePolicy: { onMissing: "estimate" } },
      "TypeError: estimate usage policy requires an estimator with a non-empty id"],
    [{ usagePolicy: { onMissing: "estimate", estimator, estimateTimeoutMs: 0 } },
      "RangeError: estimateTimeoutMs must be a positive safe integer"],
    [{ usagePolicy: { onMissing: "estimate", estimator, estimateTimeoutMs: 2 ** 31 } },
      "RangeError: estimateTimeoutMs exceeds the timer range"],
    [{ eventBufferLimits: { maxEvents: 0 } }, "RangeError: maxEvents must be a positive safe integer"],
    [{ eventBufferLimits: { maxBytes: Number.NaN } }, "RangeError: maxBytes must be a positive safe integer"],
  ])("ends the run on %j", async (options, message) => {
    const { session, model } = open(options, [])
    expect(fault(await failure(session.run("Go.")))).toBe(message)
    expect(model.attempts).toBe(0)
    await session.close()
  })

  const handler = () => undefined
  it.each([
    { imageRetention: { keepLatest: 1 }, history: new History() },
    { runtimeLimits: { later: 1 }, hooks: { later: 1, beforeStep: null }, usagePolicy: { later: 1 } },
    { lifecycleHooks: { Later: [{ handler }], Stop: undefined } },
    { historyLimits: { later: 1 }, eventBufferLimits: { later: 1 } },
  ])("accepts case %#", async options => {
    expect(await run(options)).toMatchObject({ kind: "completed", text: "ok" })
  })

  it("keeps tokens for the final report", async () => {
    const runtimeLimits = { maxTotalTokens: 30, finalReportReserveTokens: 10 }
    const { session, model } = open({ runtimeLimits }, [1, 1, 1, 0])
    const { outcome } = await session.run("Go.")
    expect({ kind: outcome.reason.kind, attempts: model.attempts }).toEqual({ kind: "budget-exhausted", attempts: 4 })
    await session.close()
  })

  it("reads one registration as a list, and ignores unknown options of a run", async () => {
    let stops = 0
    const { session } = open({ lifecycleHooks: { Stop: { handler: () => { stops++ } } } }, [])
    expect((await session.run("Go.", { later: 1 } as never)).text).toBe("Done")
    expect(stops).toBe(1)
    await session.close()
  })
})

// A caller without types can pass these. Native and WASM must give one answer.
describe("lists of a caller", () => {
  const read = (name: string) => defineTool({
    name, description: "Read.", parameters: { type: "object" }, execute: () => "ok",
  })
  const agent = defineAgent({
    id: "lists", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
  })
  async function offered(tools: unknown): Promise<unknown> {
    let names: unknown
    const registry = new ModelRegistry()
    registry.registerAdapter(["offline"], new class extends ModelAdapter {
      override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
        names = options.tools?.map(tool => tool.name)
        yield { type: "text-delta", index: 0, text: "Done" }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }())
    const session = agent.createSession({ registry, tools } as never)
    await session.run("Go.")
    await session.close()
    return names
  }

  it.each([
    [{ traceId: "" }, "", null], [{ traceId: "mine", parentSpanId: "parent" }, "mine", "parent"],
    [{ traceId: null }, expect.stringMatching(/^[0-9a-f]{32}$/), null], [{ traceId: "mine", parentSpanId: null }, "mine", null],
  ])("runs with the trace %j", async (trace, traceId, parentSpanId) => {
    const registry = new ModelRegistry()
    registry.registerAdapter(["fixture"], new class extends ModelAdapter {
      override async *stream(): AsyncGenerator<StreamChunk> {
        yield { type: "text-delta", index: 0, text: "Done" }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }())
    const session = agent.createSession({ registry, trace } as never)
    const traces: unknown[] = []
    await session.run("Go.", { onEvent(event) { if (event.type === "span-start") traces.push(event.trace) } })
    expect(traces[0]).toMatchObject({ traceId, parentSpanId })
    await session.close()
  })

  it("offers the tools of every iterable", async () => {
    const pair = [read("first"), read("second")]
    const iterable = { [Symbol.iterator]: () => pair.values() }
    for (const tools of [pair, new Set(pair), pair.values(), iterable]) {
      expect(await offered(tools)).toEqual(["first", "second"])
    }
  })

  it.each([
    [null, "Cannot use 'in' operator to search for 'names' in null"],
    [5, "Cannot use 'in' operator to search for 'names' in 5"],
    ["read", "Cannot use 'in' operator to search for 'names' in read"],
    [{ names: () => new Set(["read"]), get: read }, "Expected an array"],
  ])("refuses tools case %#", (tools, message) => {
    const create = () => agent.createSession({ registry: new ModelRegistry(), tools } as never)
    expect(create).toThrow(new TypeError(message))
  })

  it("refuses an object that is no list", () => {
    for (const value of [{}, () => 1, { length: 1, 0: read("first") }]) {
      const registry = new ModelRegistry()
      expect(() => agent.createSession({ registry, tools: value } as never)).toThrow(TypeError)
      expect(() => agent.createSession({ registry, contextSections: value } as never))
        .toThrow(new TypeError("contextSections.map is not a function"))
    }
  })
})

describe("options of a managed team", () => {
  it.each([
    [{ maxWorkers: 0 }, "TypeError: maxWorkers must be a positive integer"],
    [{ maxDependencyReportBytes: 3 }, "TypeError: maxDependencyReportBytes must be at least 4"],
    [{ maxQueued: 1_025 }, "TypeError: maxQueued must be an integer between 0 and 1024"],
    [{ maxRetainedWorkers: 0 }, "TypeError: maxRetainedWorkers must be a positive integer"],
    [{ maxTaskBytes: 1.5 }, "TypeError: maxTaskBytes must be a positive integer"],
    [{ workerTimeoutMs: 0 }, "RangeError: Timeout must be a bounded integer number of milliseconds"],
    [{ spawnTimeoutMs: 2 ** 31 }, "RangeError: Timeout must be a bounded integer number of milliseconds"],
    [{ maxPendingInputs: -1 }, "TypeError: maxPendingInputs must be a positive integer"],
    [{ leadName: "1st" },
      "TypeError: managed agent name must start with a letter and contain only letters, digits, _ or -"],
    [{ leadDescription: " " }, "TypeError: member description must be a non-empty string"],
    [{ progressUpdates: { minIntervalMs: 0 } }, "TypeError: minIntervalMs must be a positive timer-safe integer"],
    [{ progressUpdates: { minIntervalMs: 9, maxIntervalMs: 8 } }, "TypeError: minIntervalMs exceeds maxIntervalMs"],
    [{ team: { maxMessages: 0 } }, "TypeError: maxMessages must be a positive integer"],
    [{ team: { waitTimeoutMs: 0 } }, "RangeError: Timeout must be a bounded integer number of milliseconds"],
  ])("refuses %j", (options, message) => {
    let thrown: unknown
    try { openTeam(() => ({}), [], options) } catch (error) { thrown = error }
    expect(fault(thrown)).toBe(message)
  })

  it.each([
    { maxWorkers: 2 ** 40, later: 1, progressUpdates: { later: 1 } },
    { team: { maxMessages: 2 ** 40, maxMembers: 2 ** 40, maxMailboxBytes: 2 ** 40, later: 1 } },
    { lifecycleHooks: { Stop: undefined, Later: [] } },
  ])("accepts case %#", async options => {
    const { team } = openTeam(() => ({}), [], options)
    expect((await team.run("Go.")).text).toBe("lead done")
    await team.dispose()
  })

  it("applies the caps of the ledger to its lead", async () => {
    const { team } = openTeam(() => ({}), [["list_agents", {}]], {
      leadSessionOptions: { ledgerLimits: { maxModelCalls: 1 } },
    })
    expect(await failure(team.run("Go."))).toMatchObject({ message: "run exceeded 1 logical model calls" })
    await team.dispose()
  })
})
