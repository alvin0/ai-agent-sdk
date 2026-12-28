import { expect, it } from "vitest"
import { createAgentRuntime, defineAgent, ModelAdapter, ModelRegistry,
  type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { answer, call, fail, round, say, Script, sleep, tool } from "./upgrade-fixture"

interface Plan {
  prior?: number
  auto?: false
  before?: boolean
  batch?: boolean
  stream?: boolean
  delayed?: boolean
  gap?: boolean
  leave?: boolean
}

function fixture(plan: Plan, log: string[]) {
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  class Adapter extends ModelAdapter {
    override async resolveModel(provider: string, id: string) {
      return { provider, id, name: id, context: { contextWindow: 300000 } }
    }
    async *raw(request: GenerateOptions) {
      const calls = requests.length === (plan.prior ?? 0)
      requests.push(request)
      const text = answer("x")
      yield* text.slice(0, 2)
      yield* calls ? round([say("x"), call()], "tool-calls") : text.slice(2)
    }
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      for await (const chunk of this.raw(request)) {
        if (plan.gap) await sleep(1)
        yield chunk
      }
    }
  }
  registry.registerAdapter(["p"], new Adapter())
  const agent = defineAgent({ id: "test", provider: "p", model: "gpt-6-luna", instructions: "Test",
    tools: [tool(async () => { log.push("body"); return 1 })], ...plan.auto === false ? { compaction: false } : {} })
  const session = agent.createSession({ registry, hooks: {
    ...plan.before ? { beforeStep() { log.push("before"); return { kind: "proceed" as const } } } : {},
    ...plan.batch ? { afterToolBatch() { log.push("batch") } } : {},
  } })
  return { requests, session }
}

type Session = ReturnType<typeof fixture>["session"]
type Response = Awaited<ReturnType<Session["run"]>>
type Event = { type: string; status?: string }

function summary(error: Error & Pick<Response, "report">) {
  const { report } = error
  const calls = report.modelCalls.map(c => [c.status, c.reported.totalTokens ?? 0, c.error?.code].join("/"))
  return [error.message, calls.join(" "), report.usage.reported.totalTokens ?? 0,
    report.operationCounts.tool.total, report.errors.map(row => row.code).join(" ")].join(" ")
}

async function perform(session: Session, signal: AbortSignal, on: (event: Event) => boolean, plan: Plan) {
  try {
    if (!plan.stream) await session.run("hi", { signal, onEvent: e => { on(e) } })
    else {
      for await (const event of session.stream("hi", { signal })) if (on(event)) break
    }
    return "ok"
  } catch (error) {
    return summary(error as Error & Pick<Response, "report">)
  }
}

async function record(at: number, plan: Plan = {}) {
  const log: string[] = []
  const { session, requests } = fixture(plan, log)
  const prior = plan.prior ?? 0
  for (let i = 0; i < prior; i++) await session.run("previous")
  log.length = 0
  const controller = new AbortController()
  const events: string[] = []
  const stop = () => controller.abort(Error("mine"))
  const on = (event: Event) => {
    events.push(event.type + (event.status ? "/" + event.status : ""))
    if (events.length !== at + 1) return false
    if (plan.leave) return true
    if (plan.delayed) queueMicrotask(stop)
    else stop()
    return false
  }
  const result = await perform(session, controller.signal, on, plan)
  const history = session.history.messages().slice(2 * prior).map(m => m.role + m.content.length)
  await session.close()
  return [events.slice(at).join(" "), result, [requests.length - prior, log.join(" "), history.join(" ")].join(" | ")]
}

it("keeps the call and its tokens when EOF races the usage listener", async () => {
  const rows = []
  for (const gap of [false, true]) {
    for (const at of [6, 19]) {
      const expected = await record(at, { gap })
      for (const stream of [true, false]) {
        expect(await record(at, { stream, gap, delayed: true })).toEqual(expected)
      }
      rows.push(expected)
    }
  }
  expect(rows).toEqual([
    ["usage text-end span-end/aborted step-end assistant-message assistant-text span-end/aborted turn-end agent-end",
      "mine success/7/ 7 0 OPERATION_FAILED", "1 |  | user1 assistant1 user1"],
    ["usage text-end span-end/aborted step-end assistant-message assistant-text span-end/aborted turn-end agent-end",
      "mine success/7/ success/7/ 14 1 OPERATION_FAILED", "2 | body | user1 assistant2 user1 assistant1 user1"],
    ["usage text-end span-end/aborted step-end assistant-message assistant-text span-end/aborted turn-end agent-end",
      "mine aborted/7/ 7 0 OPERATION_FAILED", "1 |  | user1 assistant1 user1"],
    ["usage text-end span-end/aborted step-end assistant-message assistant-text span-end/aborted turn-end agent-end",
      "mine success/7/ aborted/7/ 14 1 OPERATION_FAILED", "2 | body | user1 assistant2 user1 assistant1 user1"],
  ])
})

it("checks cancellation at session hook settlement and at request projection", async () => {
  const rows = []
  for (const prior of [0, 1, 2]) {
    for (const delayed of [false, true]) rows.push(await record(2, { prior, delayed, before: true }))
  }
  for (const at of [2, 3, 4, 15, 16]) rows.push(await record(at, { auto: false }))
  for (const stream of [false, true]) {
    for (const delayed of [false, true]) {
      rows.push(await record(15, { prior: 1, before: true, stream, delayed }))
      rows.push(await record(15, { auto: false, stream, delayed }))
    }
  }
  expect(rows).toEqual([
    ["turn-start span-end/aborted turn-end agent-end", "mine  0 0 OPERATION_FAILED", "0 | before | user1 user1"],
    ["turn-start span-end/aborted turn-end agent-end", "mine  0 0 OPERATION_FAILED", "0 | before | user1 user1"],
    ["turn-start span-end/aborted",
      "model stream was aborted  0 0 OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED", "0 | before | user1"],
    ["turn-start span-end/aborted turn-end agent-end", "mine  0 0 OPERATION_FAILED", "0 | before | user1 user1"],
    ["turn-start span-end/aborted turn-end agent-end", "mine  0 0 OPERATION_FAILED", "0 | before | user1 user1"],
    ["turn-start span-end/aborted turn-end agent-end", "mine  0 0 OPERATION_FAILED", "0 | before | user1 user1"],
    ["turn-start span-start step-start span-end/aborted step-end span-end/aborted turn-end agent-end",
      "mine aborted/0/UNKNOWN 0 0 UNKNOWN OPERATION_FAILED", "0 |  | user1 user1"],
    ["span-start step-start span-end/aborted step-end span-end/aborted turn-end agent-end",
      "mine aborted/0/UNKNOWN 0 0 UNKNOWN OPERATION_FAILED", "0 |  | user1 user1"],
    ["step-start span-end/aborted step-end span-end/aborted turn-end agent-end",
      "mine aborted/0/USAGE_MISSING 0 0 USAGE_MISSING OPERATION_FAILED", "1 |  | user1 user1"],
    ["step-end span-end/aborted turn-end agent-end",
      "mine success/7/ 7 1 OPERATION_FAILED", "1 | body | user1 assistant2 user1 user1"],
    ["span-start step-start span-end/aborted step-end span-end/aborted turn-end agent-end",
      "mine success/7/ aborted/0/UNKNOWN 7 1 UNKNOWN OPERATION_FAILED", "1 | body | user1 assistant2 user1 user1"],
    ["step-end span-end/aborted turn-end agent-end",
      "mine success/7/ 7 1 OPERATION_FAILED", "1 | before body before | user1 assistant2 user1 user1"],
    ["step-end span-end/aborted turn-end agent-end",
      "mine success/7/ 7 1 OPERATION_FAILED", "1 | body | user1 assistant2 user1 user1"],
    ["step-end span-end/aborted turn-end agent-end",
      "mine success/7/ 7 1 OPERATION_FAILED", "1 | before body before | user1 assistant2 user1 user1"],
    ["step-end span-start step-start span-end/aborted step-end span-end/aborted turn-end agent-end",
      "mine success/7/ aborted/0/UNKNOWN 7 1 UNKNOWN OPERATION_FAILED", "1 | body | user1 assistant2 user1 user1"],
    ["step-end span-end/aborted",
      "model stream was aborted success/7/ 7 1 OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED",
      "1 | before body before | user1 assistant2 user1"],
    ["step-end span-end/aborted turn-end agent-end",
      "mine success/7/ 7 1 OPERATION_FAILED", "1 | body | user1 assistant2 user1 user1"],
    ["step-end span-end/aborted turn-end agent-end",
      "mine success/7/ 7 1 OPERATION_FAILED", "1 | before body before | user1 assistant2 user1 user1"],
    ["step-end span-end/aborted turn-end agent-end",
      "mine success/7/ 7 1 OPERATION_FAILED", "1 | body | user1 assistant2 user1 user1"],
  ])
})

it("preserves the unpaired call until a tool actually starts", async () => {
  const rows = []
  for (const at of [7, 8, 9, 10, 11, 12, 13]) {
    rows.push(await record(at, { batch: true }))
    rows.push(await record(at, { stream: true, leave: true, batch: true }))
  }
  rows.push(await record(12, { delayed: true }))
  expect(rows).toEqual([
    ["text-end span-end/success assistant-message assistant-text span-end/aborted turn-end agent-end",
      "mine success/7/ 7 0 OPERATION_FAILED", "1 |  | user1 assistant2 user1"],
    ["text-end", "ok", "1 |  | user1 assistant2 user1"],
    ["span-end/success assistant-message assistant-text span-end/aborted turn-end agent-end",
      "mine success/7/ 7 0 OPERATION_FAILED", "1 |  | user1 assistant2 user1"],
    ["span-end/success", "ok", "1 |  | user1 assistant2 user1"],
    ["assistant-message assistant-text span-end/aborted turn-end agent-end",
      "mine success/7/ 7 0 OPERATION_FAILED", "1 |  | user1 assistant2 user1"],
    ["assistant-message", "ok", "1 |  | user1 assistant2 user1"],
    ["assistant-text span-start tool-call tool-result span-end/error span-end/aborted",
      "model stream was aborted success/7/ 7 1 TOOL_ABORTED OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED",
      "1 | batch | user1 assistant2 user1"],
    ["assistant-text", "ok", "1 | batch | user1 assistant2 user1"],
    ["span-start tool-call tool-result span-end/error span-end/aborted",
      "model stream was aborted success/7/ 7 1 TOOL_ABORTED OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED",
      "1 | batch | user1 assistant2 user1"],
    ["span-start", "ok", "1 | batch | user1 assistant2 user1"],
    ["tool-call tool-result span-end/error span-end/aborted",
      "model stream was aborted success/7/ 7 1 TOOL_ABORTED OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED",
      "1 | body batch | user1 assistant2 user1"],
    ["tool-call", "ok", "1 | body batch | user1 assistant2 user1"],
    ["tool-result span-end/success span-end/aborted",
      "model stream was aborted success/7/ 7 1 OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED",
      "1 | body batch | user1 assistant2 user1"],
    ["tool-result", "ok", "1 | body batch | user1 assistant2 user1"],
    ["tool-call tool-result span-end/error step-end span-end/aborted turn-end agent-end",
      "mine success/7/ 7 1 TOOL_ABORTED OPERATION_FAILED", "1 | body | user1 assistant2 user1 user1"],
  ])
})

it("pairs the unfinished call for the next request without storing a tool result", async () => {
  const log: string[] = []
  const { session, requests } = fixture({ batch: true }, log)
  const controller = new AbortController()
  const result = await perform(session, controller.signal, event => {
    if (event.type === "assistant-message") controller.abort(Error("mine"))
    return false
  }, {})
  expect(result).toBe("mine success/7/ 7 0 OPERATION_FAILED")
  expect(log).toEqual([])
  expect(session.history.messages().map(message => message.content.map(block => block.type))).toEqual([
    ["text"], ["text", "tool-call"], ["text"],
  ])
  await session.run("again")
  const blocks = requests[1]?.messages.flatMap(message => message.content)
  expect(blocks?.filter(block => block.type === "tool-result")).toMatchObject([{
    toolCallId: "a", isError: true,
    content: [{ type: "text", text: "Error: the previous tool call was interrupted before a result was recorded" }],
  }])
  await session.close()
})

it("takes input at turn entry and parks it during a request", async () => {
  const rows = []
  for (const at of ["agent-start", "turn-start", "step-start", "assistant-message", "tool-call", "step-end"]) {
    const { session } = fixture({}, [])
    const controller = new AbortController()
    await perform(session, controller.signal, event => {
      if (event.type === at && !controller.signal.aborted) {
        session.inject("extra")
        controller.abort(Error("mine"))
      }
      return false
    }, {})
    rows.push(session.history.messages().map(message => message.content.map(block => {
      if (block.type !== "text") return block.type
      return block.text.startsWith("The previous request") ? "interruption" : block.text
    }).join("+")).join(" "))
    await session.close()
  }
  expect(rows).toEqual([
    "hi extra interruption", "hi extra interruption", "hi interruption extra",
    "hi x+tool-call interruption extra", "hi x+tool-call tool-result interruption extra",
    "hi x+tool-call tool-result extra",
  ])
})

it("skips SessionEnd when the listener stops a failed run at its end", async () => {
  const rows = []
  for (const at of ["turn-end", "agent-end", "never"]) {
    const registry = new ModelRegistry()
    registry.registerAdapter(["p"], new Script([fail()]))
    const log: string[] = []
    const session = defineAgent({ id: "test", provider: "p", model: "gpt-6-luna", instructions: "Test" })
      .createSession({ registry, lifecycleHooks: { SessionEnd: [{ handler() { log.push("end") } }] } })
    const controller = new AbortController()
    await perform(session, controller.signal, event => {
      if (event.type === at) controller.abort(Error("mine"))
      return false
    }, {})
    rows.push([...log])
    await session.close()
  }
  expect(rows).toEqual([[], [], ["end"]])
})

it("keeps the run active for a close during the final runtime delivery", async () => {
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(new Script([answer()])) } })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  const session = runtime.agent({ id: "a", instructions: "Test", model: { provider: "p", id: "gpt-6-luna" } })
    .createSession({})
  const controller = new AbortController()
  const stream = session.stream("hi", { signal: controller.signal, includeTraceEvents: true })
  let closed
  for await (const event of stream) {
    if (event.type === "usage") {
      controller.abort(Error("mine"))
      closed = runtime.close()
    }
  }
  await stream.result
  expect(await closed).toMatchObject({ activeRunsAtClose: 1, abortedRuns: 1, unsettledRuns: 0 })
})

it("drains the whole packet when a reader waits for completion at usage", async () => {
  const { session } = fixture({}, [])
  const stream = session.stream("hi")
  const delivered = []
  for await (const event of stream) {
    if (event.type === "usage") await stream.result
    if (event.type === "assistant-message" || event.type === "tool-call" || event.type === "tool-result") {
      delivered.push(event.type)
    }
  }
  expect(delivered).toEqual(["assistant-message", "tool-call", "tool-result", "assistant-message"])
  await session.close()
})
