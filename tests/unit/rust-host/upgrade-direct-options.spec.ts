import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { defineTool, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fixture, tool } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

it.each(entries)("%s passes only recognized model settings to the adapter", async entry => {
  const f = direct(entry)
  const config = { provider: "p", model: "test", reasoningEffort: "high", temperature: 0.3, topP: 0.9,
    maxTokens: 200, contextWindow: 32000, inputModalities: ["text"], stop: ["end"] }
  const outcome = await f.run({ extra: true, config: { ...config, extra: 1, effort: "low", providerOptions: { x: 2 },
    messages: [], tools: [], system: "injected" }, bounds: { extra: false } })
  expect(outcome).toMatchObject({ text: "ok", steps: 1 })
  const request = f.model.requests[0]!
  expect(request).toMatchObject(config)
  expect(request.system).not.toBe("injected")
  expect(request.messages).toHaveLength(1)
  expect(request.tools?.map(t => t.name)).toEqual(["t"])
  for (const key of ["extra", "effort", "providerOptions"]) expect(Reflect.get(request, key)).toBeUndefined()
})

it("runTurn ignores agent mode, lifecycle hooks and maxTurns", async () => {
  const f = direct("runTurn", [batch(), answer("done")])
  const outcome = await f.run({ maxTurns: 1, mode: "deep",
    lifecycleHooks: { PreToolUse: [{ handler: () => ({ continue: false }) }] } })
  expect(outcome).toMatchObject({ text: "done", steps: 2, reason: { kind: "completed" } })
  expect(f.model.requests.map(q => q.toolChoice)).toEqual([undefined, undefined])
})

it.each([[1, 3], [3, 1]])("runAgent uses maxTurns %i over maxSteps %i", async (maxTurns, maxSteps) => {
  const f = direct("runAgent", [batch()])
  const outcome = await f.run({ maxTurns, bounds: { maxSteps } })
  expect(outcome).toMatchObject({ steps: 2, reason: { kind: maxTurns === 1 ? "budget-exhausted" : "completed" } })
  expect(f.model.requests[1]?.toolChoice).toBe(maxTurns === 1 ? "none" : undefined)
})

it.each([
  ...["maxSteps", "maxToolCalls", "maxTotalTokens", "maxTurnDurationMs", "maxToolDurationMs"]
    .map(key => [{ [key]: 0 }, key + " must be a positive safe integer or 'auto'"] as const),
  ...["maxParallel", "maxToolResultBytes", "toolTeardownTimeoutMs"]
    .map(key => [{ [key]: 1.5 }, key + " must be a positive safe integer"] as const),
  [{ finalizeSteps: 9 }, "finalizeSteps must be a safe integer from 0 to 8"],
  [{ repeatToolLimit: 2, repeatToolWarningAt: 3 }, "repeatToolLimit must be >= repeatToolWarningAt"],
  [{ toolCycleLimit: 2, toolCycleWarningAt: 3 }, "toolCycleLimit must be >= toolCycleWarningAt"],
  [{ maxTotalTokens: 20, finalReportReserveTokens: 20 },
    "finalReportReserveTokens must be a non-negative safe integer below maxTotalTokens"],
  [{ toolBudgetRemindAt: [0] }, "toolBudgetRemindAt must contain only positive safe integers"],
  [{ onExhausted: "wait" }, "onExhausted must be 'force-final-answer', 'stop', or 'continue'"],
  [{ toolResultOverflow: "omit" }, "toolResultOverflow must be 'auto', 'truncate', or 'spill'"],
] as const)("runTurn explains invalid bounds %j before calling the provider", async (bounds, message) => {
  const f = direct("runTurn")
  await expect(f.run({ bounds })).rejects.toMatchObject({ message })
  expect(f.model.requests).toHaveLength(0)
})

for (const entry of entries) {
  it.each([
    { modelTimeoutMs: 1000.5, modelIdleTimeoutMs: 1000.25, teardownTimeoutMs: 200.5 },
    { hookTimeoutMs: -1, hookTeardownTimeoutMs: 0 },
    { spillStore: false },
  ])(entry + " completes with %j", async extra => {
    expect(await direct(entry, [batch()]).run(extra)).toMatchObject({ text: "ok", toolCalls: 1 })
  })

  it.each([
    [{ model: "test" }, "NO_ADAPTER", 'no adapter registered for provider route "undefined"'],
    [{ provider: "p" }, "INVALID_MODEL_INFO", 'route "p" resolved model "undefined" with mismatched identity'],
    [{ provider: "p", model: "" }, "INVALID_MODEL_INFO", 'route "p" resolved model "" with mismatched identity'],
  ] as const)(entry + " reports a model error for %j", async (config, code, message) => {
    const f = direct(entry)
    f.defaultResolver()
    expect(await f.run({ config })).toMatchObject({ reason: { kind: "error", failure: { code, message } } })
    expect(f.model.requests).toHaveLength(0)
  })

  it.each([[undefined, undefined], ["conv", undefined], [undefined, "run"], ["conv", "run"]] as const)(
    entry + " forwards conversation %s and run %s to tool, approval and interceptor",
    async (conversationId, runId) => {
      const seen: unknown[] = []
      function record(where: string, input: object) {
        seen.push([where, Reflect.get(input, "conversationId"), Reflect.get(input, "runId")])
      }
      const tools = new ToolRegistry()
      tools.register(defineTool({ name: "t", description: "t", parameters: { type: "object" },
        execute(_, ctx) { record("tool", ctx); return 1 } }))
      const accounting = { runId: "run", startOperation: () => "op", endOperation() {},
        async recordModelCall(report: object) { return { report, usageRequired: false, usageUnavailable: false } } }
      const f = direct(entry, [batch()])
      await f.run({ tools, ...conversationId ? { trace: { conversationId } } : {}, ...runId ? { accounting } : {},
        interceptors: [{ name: "check", before(ctx: object) {
          record("before", ctx)
          return { kind: "ask", reason: "check" }
        } }], approvals: { async request(ctx: object) { record("approval", ctx); return "allow" } } })
      expect(seen).toEqual(["before", "approval", "tool"].map(k => [k, conversationId, runId]))
    })

  it.each(["strict", "project"])(entry + " handles an image on a text model under %s policy", async imagePolicy => {
    const f = direct(entry)
    f.history.append({ kind: "user", message: createUserMessage({ source: { kind: "user" }, content: [
      { type: "image", source: { kind: "base64", mediaType: "image/png", data: "iVBORw0KGgo=" } },
    ] }) })
    const result = await f.run({ imagePolicy, config: { provider: "p", model: "test", inputModalities: ["text"] } })
    if (imagePolicy === "strict") {
      expect(result).toMatchObject({ reason: { kind: "error", failure: { code: "UNSUPPORTED_IMAGE_INPUT" } } })
      expect(f.model.requests).toHaveLength(0)
    } else {
      expect(result).toMatchObject({ text: "ok" })
      expect(f.model.requests[0]?.messages.at(-1)?.content).toMatchObject([{ type: "text" }])
    }
  })
}

it.each([...entries, "session"] as const)("%s preserves the caller’s trace and parent span IDs", async entry => {
  const trace = { traceId: "req_abc", parentSpanId: "parent_5" }
  const f = entry === "session" ? await fixture({ session: { trace } }) : direct(entry)
  if ("session" in f) await f.run()
  else await f.run({ trace })
  expect(new Set(f.events.flatMap(e => e.trace ? [e.trace.traceId] : []))).toEqual(new Set([trace.traceId]))
  expect(f.events.find(e => e.type === "span-start")?.trace).toMatchObject(trace)
})

it.each([1, "yes"])("compacts a long conversation when auto is %j", async auto => {
  const f = await fixture({ def: { compaction: { auto, retainTokens: 20, maxInputTokens: 1000 } } })
  await f.run("one two three four five six seven eight nine ten ".repeat(180))
  await f.run("two")
  expect(f.events.map(e => e.type).filter(t => t.startsWith("compaction"))).toEqual([
    "compaction-start", "compaction-end",
  ])
})

it.each([
  ["runTurn", { tools: null }], ["runAgent", { tools: null }], ["runAgent", { bounds: { finalizeSteps: null } }],
  ["runTurn", { hooks: { beforeCompletion: false } }], ["runAgent", { hooks: { beforeCompletion: null } }],
] as const)("%s takes the empty option %j as not given", async (entry, options) => {
  const f = direct(entry)
  expect(await f.run(options)).toMatchObject({ text: "ok", steps: 1, reason: { kind: "completed" } })
})

it("runAgent keeps the final steps of its mode when finalizeSteps is null", async () => {
  const runs = [undefined, null].map(async finalizeSteps => {
    const f = direct("runAgent", Array.from({ length: 8 }, () => batch()))
    await f.run({ mode: "deep", maxTurns: 1, bounds: { finalizeSteps } })
    return f.model.requests.map(q => [q.toolChoice, q.tools?.length])
  })
  const [usual, empty] = await Promise.all(runs)
  expect(empty).toEqual(usual)
})

it.each(entries)("%s changes the text of a tool error only for false and a function", async entry => {
  const texts = await Promise.all([undefined, null, true, "x", {}, false, (e: { code: string }) => e.code + "!"]
    .map(async toolErrorRendering => {
      const f = direct(entry, [batch(call("a", "bad")), answer()])
      f.tools.register(tool(() => { throw Error("boom") }, "bad"))
      await f.run({ toolErrorRendering })
      return JSON.stringify(f.model.requests[1]!.messages.at(-1)!.content).match(/"text":"([^"]*)"/)?.[1]
    }))
  expect(texts).toMatchInlineSnapshot(`
    [
      "[TOOL_FAILED] boom",
      "[TOOL_FAILED] boom",
      "[TOOL_FAILED] boom",
      "[TOOL_FAILED] boom",
      "[TOOL_FAILED] boom",
      "Error: boom",
      "TOOL_FAILED!",
    ]
  `)
})
