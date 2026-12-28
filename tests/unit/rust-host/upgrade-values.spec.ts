import { expect, it } from "vitest"
import { bare, batch, call, fail, fixture, report, round, say, usage } from "./upgrade-fixture"

it("treats a custom finish as completed and derives total tokens only for the turn", async () => {
  const f = await fixture({ replies: [round([say("part")], "pause")] })
  const r = bare(await f.run())
  const total = { ...usage, totalTokens: 7 }
  expect(r.outcome.reason).toEqual({ kind: "completed" })
  expect(r.outcome.usage).toEqual(total)
  expect(f.events.filter(e => e.type === "span-end").map(e => e.usage)).toEqual([usage, total])
})

it("keeps commentary in the message while returning empty answer text", async () => {
  const block = say("thinking", "commentary")
  const f = await fixture({ replies: [round([block])] })
  expect(await f.run()).toMatchObject({ text: "", message: { content: [block] } })
})

it("reports USAGE_INVALID and keeps text received before a negative counter", async () => {
  const f = await fixture({ replies: [round([say("part")], "stop", { inputTokens: -1, outputTokens: 2 })] })
  const r = bare(await f.run())
  expect(report(r)).toBe("error USAGE_MISSING USAGE_INVALID INVALID_MODEL_STREAM")
  expect(r.text).toBe("part")
  expect(r.outcome.usage).toBeUndefined()
})

it("keeps image blocks received before a provider failure", async () => {
  const block = { type: "image", source: { kind: "base64", mediaType: "image/png", data: "AQ==" } }
  const f = await fixture({ replies: [[...round([block]).slice(0, -1), ...fail()]] })
  const r = bare(await f.run())
  expect(r.message?.content).toEqual([block])
  expect(report(r)).toBe("error SERVER SERVER")
})

it.each([true, false])("omits retryable=%s from both span errors", async retryable => {
  const f = await fixture({ replies: [fail(retryable)] })
  await f.run()
  const error = { type: "ModelError", message: "bad", code: "SERVER" }
  expect(f.events.filter(e => e.type === "span-end").map(e => e.error)).toEqual([error, error])
})

it("passes an incomplete emoji in instructions unchanged", async () => {
  const instructions = "prefix" + String.fromCharCode(0xd83c)
  const f = await fixture({ def: { instructions } })
  await f.run()
  expect(JSON.stringify(f.model.requests[0])).toContain(JSON.stringify(instructions).slice(1, -1))
})

it.each([
  ["call", batch(call("b"))], ["text and call", round([say("part"), call("b")], "tool-calls")],
  ["blank", round([say(" ")])], ["empty", round([])], ["comment", round([say("note", "commentary")])],
  ["reasoning", round([{ type: "reasoning", text: "r" }])],
] as const)("requests a replacement answer after a forced final reply containing %s", async (_, reply) => {
  const f = await fixture({ def: { maxTurns: 1 }, replies: [batch(), reply] })
  const r = bare(await f.run())
  expect(r.text).toBe("ok")
  expect(r.outcome).toMatchObject({ reason: { kind: "budget-exhausted" }, toolCalls: 1 })
  expect(f.model.requests.map(req => req.toolChoice)).toEqual([undefined, "none", "none"])
})

it.each([
  ["error", fail(), "", "error"], ["truncated", round([say("part")], "max-tokens"), "part", "max-tokens"],
  ["pause", round([say("part")], "pause"), "part", "budget-exhausted"],
] as const)("ends a forced final step on %s without a replacement", async (_, reply, text, kind) => {
  const f = await fixture({ def: { maxTurns: 1 }, replies: [batch(), reply] })
  const r = bare(await f.run())
  expect(r.text).toBe(text)
  expect(r.outcome.reason.kind).toBe(kind)
  expect(f.model.requests.map(req => req.toolChoice)).toEqual([undefined, "none"])
})

it.each([
  [{ traceId: "" }, "", null], [{ traceId: "mine", parentSpanId: "parent" }, "mine", "parent"],
  [{ traceId: null }, expect.stringMatching(/^[0-9a-f]{32}$/), null], [{ traceId: "mine", parentSpanId: null }, "mine", null],
])("opens a session with the trace %j", async (trace, traceId, parentSpanId) => {
  const f = await fixture({ session: { trace } })
  await f.run()
  expect(f.events.find(e => e.type === "span-start")?.trace).toMatchObject({ traceId, parentSpanId })
})

it("shows the marker of a kept answer in the span of the run and the answer in the result", async () => {
  const marker = "<<deep-mode:answer-unchanged>>"
  const f = await fixture({ def: { mode: "deep" }, replies: [round([say("draft")]),
    batch(call("a", "submit_result", '{"summary":"s","evidence":["e"]}')), round([say(marker)])] })
  const r = bare(await f.run())
  expect(r.text).toBe("draft")
  expect(f.events.filter(e => e.type === "span-end").at(-1)?.output).toEqual({ reason: { kind: "completed" }, text: marker })
})

it.each([{ usagePolicy: { onMissing: null } }, { hooks: { beforeCompletion: false } }, { hooks: { beforeCompletion: 0 } }])(
  "takes the empty session option %j as not given", async session => {
    const f = await fixture({ session })
    expect(await f.run()).toMatchObject({ text: "ok", outcome: { reason: { kind: "completed" } } })
  })
