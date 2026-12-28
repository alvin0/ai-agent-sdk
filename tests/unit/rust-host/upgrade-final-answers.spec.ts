import { expect, it } from "vitest"
import { answer, bare, batch, call, fail, fixture, report, round, say } from "./upgrade-fixture"

it.each([
  ["labelled answer before a call", batch(say("final", "final-answer"), call("b")), 100],
  ["answer after a call", batch(call("b"), say("final")), 100],
  ["last available tokens", batch(call("b"), say("final")), 14],
] as const)("keeps a forced answer with %s and a tool-calls finish", async (_, reply, maxTotalTokens) => {
  const f = await fixture({ def: { maxTurns: 1 }, session: { runtimeLimits: { maxTotalTokens } },
    replies: [batch(), reply] })
  const r = bare(await f.run())
  expect(r.text).toBe("final")
  expect(r.message?.content).toEqual([say("final", "final-answer")])
  expect(r.report.modelCalls.map(c => c.finishReason)).toEqual(["tool-calls", "tool-calls"])
  expect(r.outcome).toMatchObject({ toolCalls: 1,
    reason: { kind: "budget-exhausted", budget: "steps", forcedFinalAnswer: true } })
  expect(f.events.filter(e => e.type === "tool-call")).toHaveLength(1)
})

it.each(["before", "after"])("retains only commentary %s a tool in a failed forced reply", async position => {
  const blocks = [say("partial"), call("b")]
  if (position === "after") blocks.reverse()
  const reply = [...batch(...blocks).slice(0, -1), ...fail()]
  const f = await fixture({ def: { maxTurns: 1 }, replies: [batch(), reply] })
  const r = bare(await f.run())
  expect(r.message?.content).toEqual([say("partial", "commentary")])
  expect(r.report.modelCalls.map(c => c.finishReason)).toEqual(["tool-calls", "error"])
  expect(report(r)).toBe("error SERVER SERVER")
  expect(r.text).toBe("")
})

it("keeps a preamble without retrying an invalid forced call when tokens run out", async () => {
  let errors = 0
  const f = await fixture({ def: { maxTurns: 1 }, replies: [batch(), batch(say("plan"), call("b"))],
    session: { runtimeLimits: { maxTotalTokens: 14 }, hooks: { onRequestError() { errors++; return "retry" } } } })
  const r = bare(await f.run())
  expect(errors).toBe(0)
  expect(r.message?.content).toEqual([say("plan", "commentary")])
  expect(r.report.modelCalls.map(c => c.finishReason)).toEqual(["tool-calls", "tool-calls"])
  expect(r.outcome.reason).toEqual({ kind: "budget-exhausted", budget: "steps", forcedFinalAnswer: false })
})

const prompt = "Your last reply contained no answer. Tools are disabled now. Write the answer for the user now, " +
  "in text, from the evidence already gathered, and state what could not be checked."

it.each([
  ["basic", "stop", round([])], ["basic", "error", fail()],
  ["deep", "stop", round([])], ["deep", "error", fail()], ["deep", "tool-calls", batch(call("b"))],
] as const)("retries empty %s output once and skips the error hook for the replacement ending in %s",
  async (mode, end, replacement) => {
    let errors = 0
    const f = await fixture({ def: { mode, maxTurns: 1 }, replies: [batch(), round([]), replacement],
      session: { hooks: { onRequestError() { errors++; return "retry" } } } })
    const r = bare(await f.run())
    expect(errors).toBe(0)
    expect(f.model.requests.map(x => x.toolChoice)).toEqual([undefined, "none", "none"])
    expect(f.model.requests[2]?.messages.at(-1)).toMatchObject({
      source: { kind: "app", producer: "forced-answer-empty" }, content: [say(prompt)],
    })
    expect(r.report.modelCalls.map(c => c.finishReason)).toEqual(["tool-calls", "stop", end])
    expect(r.outcome.reason.kind).toBe(end === "error" ? "error" : "budget-exhausted")
    expect(r.text).toBe("")
  })

it.each(["basic", "deep"])("offers an invalid %s forced call to onRequestError before an empty retry", async mode => {
  const seen: unknown[] = []
  const hooks = { onRequestError(c: { failure: object; step: number; retries: number; consecutiveFailures: number }) {
    seen.push([c.step, c.retries, c.consecutiveFailures, c.failure])
    return "retry"
  } }
  const f = await fixture({ def: { mode, maxTurns: 1 }, session: { hooks },
    replies: [batch(), batch(say("pre"), call("b")), round([]), answer("end")] })
  const r = await f.run()
  expect(r.text).toBe("end")
  expect(seen).toEqual([[2, 0, 1, { code: "INVALID_TOOL_CALL",
    message: "model emitted a host tool call during the final output phase" }]])
  const choices = [undefined, "none", "none", "none"]
  expect(f.model.requests.map(x => x.toolChoice)).toEqual(mode === "deep" ? [...choices, undefined] : choices)
  expect(f.model.requests[3]?.messages.at(-1)?.content).toEqual([say(prompt)])
})

it.each(["forced", "structured"])("does not refresh context sections for the %s answer", async kind => {
  let resolves = 0
  const contextSections = [{ id: "s", resolve() { return { text: "S", revision: String(++resolves) } } }]
  const structured = kind === "structured"
  const outputFormat = { type: "json_schema", name: "o", schema: { type: "object" } }
  const f = await fixture({ def: { maxTurns: 1, ...structured ? { outputFormat } : {} },
    session: { contextSections }, replies: [structured ? answer("plan") : batch(), answer('{"a":1}')] })
  expect((await f.run()).text).toBe('{"a":1}')
  expect(resolves).toBe(1)
  expect(f.model.requests.map(x => x.toolChoice)).toEqual([undefined, "none"])
})

it.each(["recovered", "restored"])("attributes the %s answer to the root span", async kind => {
  const restored = kind === "restored"
  const f = await fixture({ def: { mode: restored ? "deep" : "basic", maxTurns: 1 },
    replies: restored ? [answer("first"), answer("other")] : [fail()],
    session: { hooks: { onTerminalRecovery: () => "recovered" } } })
  const r = await f.run()
  expect(r.text).toBe(restored ? "first" : "recovered")
  const root = f.events.find(e => e.type === "span-start")?.trace
  expect(root?.spanId).toBeTruthy()
  const messages = f.events.filter(e => e.type === "assistant-message")
  expect(messages.at(-1)).toMatchObject({ trace: root, message: { content: [say(r.text, "final-answer")] } })
  const texts = f.events.filter(e => e.type === "assistant-text")
  expect(texts.map(e => e.text)).toEqual(restored ? ["first", "other"] : ["recovered"])
  expect(texts.map(e => e.trace?.spanId)).toEqual(restored
    ? messages.slice(0, 2).map(e => e.trace?.spanId) : [root?.spanId])
})

it.each(["commentary", "final-answer"] as const)("does not end an empty cut-off %s block", async phase => {
  const f = await fixture({ replies: [[{ type: "text-delta", index: 0, text: "", phase }, ...fail()]] })
  expect(report(await f.run())).toBe("error USAGE_MISSING SERVER SERVER")
  expect(f.events.filter(e => e.type === "text-end" || e.type === "assistant-text")).toEqual([])
})

it.each(["commentary", "final-answer"] as const)("preserves %s on incomplete text", async phase => {
  const f = await fixture({ replies: [[{ type: "text-delta", index: 0, text: "part", phase }, ...fail()]] })
  const r = await f.run()
  expect(r.message?.content).toEqual([say("part", phase)])
  expect(f.events.filter(e => e.type === "text-end")).toMatchObject([{ incomplete: true, text: "part", phase }])
  expect(f.events.filter(e => e.type === "assistant-text")).toMatchObject([{ text: "part", phase }])
})

it.each(["basic", "deep"])("retains half an emoji when appending %s forced instructions", async mode => {
  const instructions = "Do " + String.fromCharCode(0xd83c) + " it"
  const f = await fixture({ def: { mode, instructions, maxTurns: 1 }, replies: [batch()] })
  await f.run()
  const forced = f.model.requests[1]
  expect(forced?.toolChoice).toBe("none")
  expect(forced?.system).toContain(instructions)
  expect(forced?.system).toContain("Tool use is now")
})

it("delivers a deep answer only once across compaction and an unconfirmed self-check", async () => {
  const f = await fixture({ def: { mode: "deep", maxTurns: 1, compaction: { maxInputTokens: 1000, retainTokens: 20 } },
    replies: [answer("original"), answer("short"), answer("different")] })
  const r = await f.run("one two three four five six seven eight nine ten ".repeat(180))
  expect(r.text).toBe("original")
  expect(report(r, "compaction")).toBe("success compaction=total1,success1")
  expect(f.events.filter(e => e.type === "assistant-text").map(e => e.text)).toEqual(["original", "different"])
  expect(f.events.filter(e => ["assistant-text", "compaction-end"].includes(e.type)).map(e => e.type))
    .toEqual(["assistant-text", "compaction-end", "assistant-text"])
})

it("counts consecutive failures on a second forced deep request before retrying an empty answer", async () => {
  const seen: unknown[] = []
  const hooks = { onRequestError(c: { failure: { code: string }; step: number; retries: number;
    consecutiveFailures: number }) {
    seen.push([c.step, c.failure.code, c.retries, c.consecutiveFailures])
    return "retry"
  } }
  const f = await fixture({ def: { mode: "deep", maxTurns: 1 }, session: { hooks },
    replies: [batch(), fail(true), batch(call("b")), round([]), answer("fixed")] })
  const r = await f.run()
  expect(seen).toEqual([[2, "SERVER", 0, 1], [3, "INVALID_TOOL_CALL", 1, 2]])
  expect(r.text).toBe("fixed")
  expect(f.model.requests.map(x => x.toolChoice)).toEqual([undefined, "none", "none", "none", "none", undefined])
  expect(f.model.requests[4]?.messages.at(-1)?.content).toEqual([say(prompt)])
  expect(report(r, "model-call")).toBe("success USAGE_MISSING SERVER model-call=total6,success5,error1")
})
