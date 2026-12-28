import { expect, it } from "vitest"
import { answer, bare, batch, call, fail, fixture, report, round, say, tool } from "./upgrade-fixture"

const full = "This call was not run: the turn has spent its token budget. Answer now from what you already have, " +
  "and say plainly what is unverified or unfinished."
const cut = "This call was\n\n[... 32 estimated tokens omitted from the middle ...]\n\nnished.\n\n" +
  "[Output was 37 estimated tokens, over this call's budget of 5. Omitted output does not mean the operation " +
  "failed. Check an existing receipt or current state; repeat the operation only when the host confirms it is safe.]"

it.each([5, 37])("reports a declined call to the batch hook with a %i-token result allowance", async limit => {
  const batches: unknown[] = []
  let executions = 0
  const f = await fixture({ def: { tools: [tool(() => ++executions)] }, replies: [batch()],
    session: { runtimeLimits: { maxTotalTokens: 7, maxToolResultTokens: limit },
      hooks: { afterToolBatch(rows: unknown) { batches.push(rows) } } } })
  const r = bare(await f.run())
  const result = { isError: false, content: [say(limit === 5 ? cut : full)],
    meta: { declined: true, reason: "tokens", ...limit === 5 ? { outputTruncated: { estimatedTokens: 37, budget: 5 } }
      : {} } }
  expect(executions).toBe(0)
  expect(batches).toEqual([[{ toolName: "t", toolCallId: "a", isError: false }]])
  expect(f.events.filter(e => e.type === "tool-result")).toMatchObject([{ declined: true, dispatched: false, result }])
  expect(r.outcome.reason).toEqual({ kind: "budget-exhausted", budget: "tokens", forcedFinalAnswer: false })
  expect(report(r, "tool")).toBe("success tool=total1,success1")
})

it.each([true, false])("runs the exempt tool after spending all tokens with concurrency safety %s", async safe => {
  const ran: string[] = []
  const free = { ...tool(id => ran.push(id), "free", safe), budgetExempt: true }
  const f = await fixture({ def: { tools: [tool(id => ran.push(id), "t", safe), free] },
    session: { runtimeLimits: { maxTotalTokens: 7 } }, replies: [batch(call(), call("b", "free"))] })
  const r = bare(await f.run())
  expect(ran).toEqual(["b"])
  expect(r.outcome.toolCalls).toBe(0)
  expect(f.events.filter(e => e.type === "tool-result").map(e => e.result)).toMatchObject([
    { meta: { declined: true, reason: "tokens" } }, { isError: false, value: 1 },
  ])
})

it.each([6, 7])("completes a seven-token answer against a %i-token ceiling", async maxTotalTokens => {
  const f = await fixture({ session: { runtimeLimits: { maxTotalTokens } } })
  expect(bare(await f.run()).outcome.reason).toEqual({ kind: "completed" })
  expect(f.model.requests).toHaveLength(1)
})

it.each([false, true])("forces an answer for an oversized denied batch with parallel=%s", async safe => {
  const f = await fixture({ def: { maxToolCalls: 1, tools: [tool(undefined, "t", safe)] },
    replies: [batch(call(), call("b"))],
    session: { interceptors: [{ name: "policy", before: () => ({ kind: "deny", reason: "no" }) }] } })
  const r = bare(await f.run())
  expect(r.outcome).toMatchObject({ toolCalls: 0,
    reason: { kind: "budget-exhausted", budget: "tool-calls", forcedFinalAnswer: true } })
  expect(report(r, "tool")).toBe("success TOOL_DENIED TOOL_DENIED tool=total2,error2")
  expect(f.model.requests.map(x => x.toolChoice)).toEqual([undefined, "none"])
})

it.each([true, false])("puts budget notices and warnings before injected input after tool failure=%s", async broken => {
  const t = tool(() => {
    if (broken) throw Error("bad")
    return 1
  })
  const f = await fixture({ slow: true, def: { maxTurns: 2, maxToolCalls: 7, tools: [t] },
    replies: [[{ type: "text-delta", index: 0, text: "plan" }, ...batch().map(
      chunk => "index" in chunk ? { ...chunk, index: 1 } : chunk)]],
    session: { runtimeLimits: { maxTotalTokens: 10, consecutiveToolErrorWarningAt: 1, repeatToolWarningAt: 1 } },
    event(e) { if (e.type === "text-delta" && f.model.requests.length === 1) f.session.inject("more") } })
  await f.run()
  expect(f.session.snapshot().history.entries.map(({ event }) =>
    event.kind === "user" && event.message.source.kind === "app" ? event.message.source.producer : event.kind))
    .toEqual(["user", "assistant", "tool-call", "tool-result", "tool-loop-budget-guard",
      ...broken ? ["tool-loop-error-guard"] : [], "tool-loop-repeat-guard", "tool-loop-token-guard",
      "tool-loop-step-guard", "user", "assistant"])
  expect(f.model.requests[1]?.messages.at(-1)?.content).toEqual([say("more")])
})

it("keeps three work steps available after a free retry without warning about two remaining", async () => {
  const f = await fixture({ replies: [fail(true), batch()], session: { hooks: { onRequestError: () => "retry" } } })
  await f.run()
  expect(f.model.requests).toHaveLength(3)
  expect(f.session.snapshot().history.entries.map(x => x.event.kind))
    .toEqual(["user", "assistant", "tool-call", "tool-result", "assistant"])
})

it.each([false, true])("reports max-tokens ahead of missing usage with forced final=%s", async forced => {
  const last = round([say("cut")], "max-tokens").filter(c => c.type !== "usage")
  const f = await fixture({ def: { maxTurns: 1 }, session: { runtimeLimits: { maxTotalTokens: 30 } },
    replies: forced ? [batch(), last] : [last] })
  const r = bare(await f.run())
  expect(r.outcome.reason).toEqual({ kind: "max-tokens" })
  expect(report(r)).toBe("success USAGE_MISSING")
  expect(r.text).toBe("cut")
})

it.each([[26, 2], [27, 3]])(
  "reserves the costliest deep request for confirmation at %i tokens (%i requests)", async (maxTotalTokens, count) => {
    const expensive = round([call()], "tool-calls", { inputTokens: 8, outputTokens: 2 })
    const f = await fixture({ def: { maxTurns: 2, mode: "deep" },
      replies: [expensive, answer("first"), answer("other")],
      session: { runtimeLimits: { maxTotalTokens } } })
    expect((await f.run()).text).toBe("first")
    expect(f.model.requests).toHaveLength(count)
    if (count === 3) expect(f.model.requests[2]?.messages).toContainEqual(
      expect.objectContaining({ source: { kind: "app", producer: "deep-mode-self-check" } }))
  })
