import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fail, fixture, rejected, report, round } from "./upgrade-fixture"

type Context = { signal: AbortSignal }

it.each(["basic", "deep"])("retires model, hook, tool and section signals at the end of a %s run", async mode => {
  const signals: AbortSignal[] = []
  const t = defineTool({ name: "t", description: "t", parameters: { type: "object" },
    execute(_, ctx) { signals.push(ctx.signal); return 1 } })
  const hooks = {
    beforeStep(c: Context) { signals.push(c.signal); return { kind: "proceed" } },
    onTurnEnd(c: Context) { signals.push(c.signal); return { kind: "yield" } },
  }
  const contextSections = [{ id: "s", resolve(c: Context) {
    signals.push(c.signal)
    return { text: "S", revision: "1" }
  } }]
  const f = await fixture({ def: { mode, tools: [t] }, replies: [batch()], session: { hooks, contextSections } })
  await f.run()
  expect(signals).toHaveLength(6)
  expect(f.model.requests).toHaveLength(2)
  for (const signal of [...signals, ...f.model.requests.map(req => req.signal)]) {
    expect(signal?.aborted).toBe(true)
    expect(signal?.reason).toEqual(Error("turn event consumer stopped"))
  }
})

it.each([true, false])("reports cancellation before start with lifecycle hooks enabled=%s", async enabled => {
  const control = new AbortController()
  control.abort(Error("early"))
  let starts = 0
  const lifecycleHooks = enabled ? { SessionStart: [{ handler() { starts++ } }] } : undefined
  const f = await fixture({ control, slow: true, session: { lifecycleHooks } })
  const e = await rejected(f.run())
  expect(e).toMatchObject({ name: "AgentRunError", message: "early" })
  expect(starts).toBe(0)
  expect(f.model.requests).toHaveLength(0)
  expect(f.types()).toBe(enabled ? "" : "agent-start span-start turn-start span-end turn-end agent-end")
  expect(report(e, "turn", "model-call", "hook", "skill", "memory")).toBe("aborted OPERATION_FAILED" +
    (enabled ? "" : " turn=total1,aborted1 skill=total1,success1 memory=total1,success1"))
})

it.each(["onTurnEnd", "beforeCompletion"])("rejects a user-sourced continuation from %s with a root span error",
  async hook => {
    const msg = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "again" }] })
    const f = await fixture({ session: { hooks: { [hook]: () => ({ kind: "continue", messages: [msg] }) } } })
    const e = await rejected(f.run())
    const message = "Turn continuation requires app-sourced user messages"
    expect(e.cause).toEqual(new TypeError(message))
    expect(report(e, "turn")).toBe("error OPERATION_FAILED OPERATION_FAILED turn=total1,error1")
    expect(f.types()).toBe("agent-start span-start turn-start span-start step-start text-delta usage text-end " +
      "span-end step-end assistant-message assistant-text span-end")
    expect(f.events.at(-1)).toMatchObject({ trace: f.events[1]?.trace, status: "error",
      error: { type: "TypeError", message } })
  })

it("reports the model-call ledger limit for both the turn and the run", async () => {
  const f = await fixture({ replies: [batch(call(), call("b"))], session: { ledgerLimits: { maxModelCalls: 1 } } })
  const e = await rejected(f.run())
  expect(e.message).toBe("run exceeded 1 logical model calls")
  expect(report(e, "turn", "model-call")).toBe(
    "error LEDGER_LIMIT_EXCEEDED LEDGER_LIMIT_EXCEEDED turn=total1,error1 model-call=total1,success1")
})

it("records five failure rows when approval is cancelled with a batch hook installed", async () => {
  const control = new AbortController()
  let batches = 0
  const request = () => new Promise<never>((_, reject) => {
    control.signal.addEventListener("abort", () => reject(control.signal.reason), { once: true })
    setTimeout(() => control.abort(Error("stop")), 5)
  })
  const f = await fixture({ slow: true, control, replies: [batch()], session: { approvals: { request },
    interceptors: [{ name: "approval", before: () => ({ kind: "ask" }) }],
    hooks: { afterToolBatch() { batches++ } } } })
  const e = await rejected(f.run())
  expect(batches).toBe(1)
  expect(e.message).toBe("model stream was aborted")
  expect(report(e, "user-input", "tool")).toBe(
    "aborted OPERATION_FAILED TOOL_ABORTED OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED " +
    "tool=total1,error1 user-input=total1,aborted1")
})

const long = "one two three four five six seven eight nine ten ".repeat(60)
const compaction = { maxInputTokens: 1000, retainTokens: 20 }

it.each(["PreCompact", "PostCompact"])("stops automatic compaction at %s and reports the stop three times",
  async hook => {
    const lifecycleHooks = { [hook]: [{ handler: () => ({ continue: false, stopReason: "halt" }) }] }
    const f = await fixture({ def: { compaction }, session: { lifecycleHooks }, replies: [answer(), answer("short")] })
    await f.run(long.repeat(3))
    f.events.length = 0
    const e = await rejected(f.run())
    const post = hook === "PostCompact"
    expect(e.message).toBe("halt")
    expect(report(e, "turn", "compaction")).toBe(
      "error LIFECYCLE_HOOK_STOP LIFECYCLE_HOOK_STOP LIFECYCLE_HOOK_STOP turn=total1,error1" +
      (post ? " compaction=total1,success1" : ""))
    expect(f.types()).toBe("agent-start span-start turn-start " +
      (post ? "span-start compaction-start compaction-end span-end " : "") + "span-end")
  })

it("keeps the successful summary when the runtime aborts inside PostCompact", async () => {
  const control = new AbortController()
  const lifecycleHooks = { PostCompact: [{ handler() { control.abort(Error("post")) } }] }
  const f = await fixture({ slow: true, runtime: true, control, def: { compaction },
    session: { lifecycleHooks }, replies: [answer(), answer("short")] })
  await f.run(long.repeat(3))
  f.events.length = 0
  const e = await rejected(f.run())
  expect(e.message).toBe("Agent run did not complete")
  expect(report(e, "compaction", "hook")).toBe(
    "aborted OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED " +
    "compaction=total1,success1 hook=total2,aborted2")
  expect(f.types()).toBe("turn-start compaction-start compaction-end error")
})

it.each([
  ["empty", round([]), "OPERATION_FAILED"], ["tool", batch(), "OPERATION_FAILED"],
  ["provider failure", fail(), "USAGE_MISSING SERVER OPERATION_FAILED"],
] as const)("keeps answering after an automatic summary with %s", async (_, summary, errors) => {
  const f = await fixture({ def: { compaction }, replies: [answer(), summary, answer("continued")] })
  await f.run(long.repeat(3))
  const r = await f.run()
  expect(r.text).toBe("continued")
  expect(report(r, "compaction")).toBe("success " + errors + " compaction=total1,error1")
  expect(f.session.snapshot().history.entries.map(x => x.event.kind))
    .toEqual(["user", "assistant", "user", "compaction-start", "compaction-end", "assistant"])
})

it("records missing usage and an aborted model call when cancelled during automatic summarization", async () => {
  const control = new AbortController()
  const f = await fixture({ control, slow: true, def: { compaction }, replies: [answer(), () => {
    control.abort(Error("halt"))
    return answer("short")
  }] })
  await f.run(long.repeat(3))
  const e = await rejected(f.run())
  expect(e.message).toBe("model stream was aborted")
  expect(report(e, "model-call", "compaction")).toBe(
    "aborted USAGE_MISSING OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED " +
    "model-call=total1,aborted1 compaction=total1,error1")
})

const over = "compaction summary response exceeded its resource limit"
it.each([
  ["after finish", [...answer("a"), ...answer("b")], {},
    "compaction summarizer emitted data after its terminal finish chunk"],
  ["over bytes", answer("a".repeat(400)), { maxSummaryResponseBytes: 300 }, over],
  ["over events", answer("short"), { maxSummaryStreamEvents: 4 }, over],
] as const)("rejects summary text %s", async (_, summary, limits, message) => {
  const f = await fixture({ def: { compaction: { maxInputTokens: 100000, ...limits } },
    replies: [answer(long), answer(long), answer(long), [...summary]] })
  for (let i = 0; i < 3; i++) await f.run(long)
  const e = await rejected(f.session.compact())
  expect(e.message).toBe(message)
  expect(f.session.snapshot().history.entries.map(x => x.event.kind).slice(-2))
    .toEqual(["compaction-start", "compaction-end"])
})
