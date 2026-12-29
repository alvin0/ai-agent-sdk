// The independent Rust consumer checks the same stable observations against this file.
import { readFileSync } from "node:fs"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { Script, answer, batch, call, fail, sleep } from "./upgrade-fixture"

const fixturePath = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: Record<string, unknown> = JSON.parse(readFileSync(fixturePath, "utf8"))
const definition = { id: "helper", provider: "mock", model: "m-1", instructions: "Be short." }
const question = "Weather in Hue?"

function requestView(request: GenerateOptions) {
  return {
    provider: request.provider, model: request.model, system: request.system,
    messages: request.messages.map(message => [message.role, message.content]),
    tools: request.tools ?? [], choice: request.toolChoice ?? null,
  }
}

function registryFor(model: Script) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["mock"], model)
  return registry
}

it("checks the agent definition and opens a session", async () => {
  expect(() => defineAgent({ ...definition, id: "" })).toThrow()
  expect(() => defineAgent({ ...definition, maxTurns: 0 })).toThrow()
  const session = defineAgent(definition).createSession({ registry: registryFor(new Script([])) })
  await session.close()
})

it.each([
  ["answer", undefined], ["weather", { city: "Hue" }], ["invalid", {}], ["failure", { city: "fail" }],
] as const)("shares request, stream, result and usage for %s", async (name, args) => {
  let executions = 0
  const weather = defineTool({
    name: "weather", description: "Weather of a city",
    parameters: { type: "object", properties: { city: { type: "string" } }, required: ["city"] },
    parse(raw: unknown) {
      if (!raw || typeof raw !== "object" || !("city" in raw) || typeof raw.city !== "string") {
        throw Error("missing field `city`")
      }
      return { city: raw.city }
    },
    execute({ city }) {
      executions++
      if (city === "fail") throw Error("offline")
      return { city, degrees: 21 }
    },
  })
  const first = args ? [batch(call("w1", "weather", JSON.stringify(args)))] : []
  const model = new Script([...first, answer("21 C")])
  const agent = defineAgent({ ...definition, tools: args ? [weather] : [] })
  const session = agent.createSession({ registry: registryFor(model) })
  try {
    const events = []
    const reader = session.stream(question)
    for await (const event of reader) {
      events.push(event.type)
      if (event.type === "text-delta") await sleep(15)
    }
    const { text, outcome, report } = await reader.result
    expect({
      events, requests: model.requests.map(requestView), executions, text, reason: outcome.reason.kind,
      steps: outcome.steps, toolCalls: outcome.toolCalls, usage: outcome.usage, modelCalls: report.modelCalls.length,
    }).toEqual(expected[name])
  } finally {
    await session.close()
  }
})

const batches: Record<string, string[]> = {
  parallel: ["abcXd"], many: ["ab", "cd"], step: ["a"], calls: ["ab"], tokens: ["a"],
  tool: ["a"], timeout: ["a"],
}
const scenarios = [...Object.keys(batches), "before", "text", "failed", "model-time", "retry"]

function plannedModel(name: string) {
  const first = (batches[name] ?? []).map(ids => batch(...[...ids].map(id => call(id, id === "X" ? "x" : "t"))))
  if (name === "failed") first.push(fail())
  if (name === "retry") first.push([{ type: "usage", usage: { inputTokens: 2, outputTokens: 1 } }, ...fail(true)])
  return new class extends Script {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      const initial = !this.requests.length
      for await (const chunk of super.stream(request)) {
        if (name === "model-time" && initial) await sleep(60)
        yield chunk
        if (name === "text" && initial && chunk.type === "text-delta") await sleep(40)
      }
    }
  }([...first, answer("21 C"), answer("21 C")])
}

function plannedTools(name: string, executions: string[], controller: AbortController) {
  const make = (t: string) => defineTool({
    name: t, description: t, parameters: { type: "object" },
    isConcurrencySafe: () => t === "t",
    ...name === "timeout" ? { timeoutMs: 15 } : {},
    async execute(_, ctx) {
      executions.push(ctx.callId)
      if (name === "tool") controller.abort("stop")
      if (name === "timeout" || name === "tool") await sleep(55)
      if (name === "parallel") await sleep(ctx.callId === "a" ? 20 : 3)
      return ctx.callId
    },
  })
  return batches[name] ? [make("t"), ...name === "parallel" ? [make("x")] : []] : []
}

it.each(scenarios)("shares requests, events, outcome, history and accounting for %s", async name => {
  const events: string[] = []
  const executions: string[] = []
  const controller = new AbortController()
  const model = plannedModel(name)
  const agent = defineAgent({
    ...definition, tools: plannedTools(name, executions, controller),
    ...name === "step" ? { maxTurns: 1 } : {}, ...name === "calls" ? { maxToolCalls: 1 } : {},
  })
  const session = agent.createSession({
    registry: registryFor(model),
    ...name === "retry" ? {
      hooks: {
        async onRequestError({ failure, retries, consecutiveFailures }: {
          failure: { code: string }, retries: number, consecutiveFailures: number,
        }) {
          expect([failure.code, retries, consecutiveFailures]).toEqual(["SERVER", 0, 1])
          await sleep(1)
          return "retry" as const
        },
      },
    } : {},
    runtimeLimits: {
      maxParallelToolCalls: 2,
      ...name === "tokens" ? { maxTotalTokens: 7 } : {},
      ...name === "model-time" ? { modelTimeoutMs: 15 } : {},
    },
  })
  if (name === "before") controller.abort("stop")
  const invoke = async () => {
    try {
      const { text, outcome, report } = await session.run(question, {
        signal: controller.signal,
        onEvent(e) {
          events.push(e.type)
          if (name === "text" && e.type === "text-delta") controller.abort("stop")
        },
      })
      const modelCalls = report.modelCalls.length
      if (outcome.reason.kind === "error") {
        const { code: error, message } = outcome.reason.failure
        return { error, message, modelCalls, total: report.usage.reported.totalTokens ?? 0 }
      }
      return { text, reason: outcome.reason, steps: outcome.steps, toolCalls: outcome.toolCalls,
        usage: outcome.usage, modelCalls }
    } catch (cause) {
      if (!controller.signal.aborted) throw cause
      const { code: error, report } = cause as Error & { code: string, report: Awaited<ReturnType<typeof session.run>>["report"] }
      expect(error).toBe("AGENT_RUN_FAILED")
      return { error: "cancelled", modelCalls: report.modelCalls.length, total: report.usage.reported.totalTokens ?? 0 }
    }
  }
  try {
    const result = await invoke()
    if ("error" in result || name === "step") await session.run("Again")
    const observation = { events, requests: model.requests.map(requestView), executions, ...result }
    expect(observation).toEqual(expected[name])
  } finally {
    await session.close()
  }
})
