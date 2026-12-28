import { expect, it } from "vitest"
import type { StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { bare, fail, fixture, rejected, report, round, say, usage } from "./upgrade-fixture"

const first = { type: "text-delta", index: 0, text: "a" } as const
const total = { ...usage, totalTokens: 7 }
const invalid = { type: "text-delta", index: 0, text: 5 } as unknown as StreamChunk

for (const [limit, runtimeLimits] of [
  ["1-event", { maxModelStreamEvents: 1 }], ["55-byte", { maxModelResponseBytes: 55 }],
] as const) {
  it.each([
    ["usage", round([]), undefined, "MODEL_RESPONSE_TOO_LARGE"],
    ["failure", fail(), "error", "USAGE_MISSING SERVER MODEL_RESPONSE_TOO_LARGE"],
    ["finish", round([], "max-tokens").slice(1), "max-tokens", "USAGE_MISSING MODEL_RESPONSE_TOO_LARGE"],
  ] as const)("accounts for the %s chunk crossing the " + limit + " limit", async (_, chunks, end, rows) => {
    const coverage = end === undefined ? "complete" : "missing"
    const f = await fixture({ session: { runtimeLimits }, replies: [[first, ...chunks]] })
    const r = bare(await f.run())
    expect(report(r, "model-call")).toBe("error " + rows + " model-call=total1,aborted1")
    expect(r.outcome.reason).toEqual({ kind: "error", failure: { code: "MODEL_RESPONSE_TOO_LARGE",
      message: "model response exceeds the " + limit + " limit" } })
    expect(r.report.modelCalls).toMatchObject([{ coverage, status: "aborted",
      reported: coverage === "complete" ? total : {} }])
    expect(r.report.modelCalls[0]?.finishReason).toBe(end)
    expect(r.text).toBe("a")
  })

  it.each([
    ["usage", round([], "stop", { inputTokens: -1 }), "usage inputTokens must be a non-negative safe integer",
      "error USAGE_MISSING USAGE_INVALID INVALID_MODEL_STREAM"],
    ["text", [invalid], "text delta must be a string", "error USAGE_MISSING INVALID_MODEL_STREAM"],
  ] as const)("reports invalid %s before the " + limit + " limit", async (name, chunks, message, rows) => {
    const f = await fixture({ session: { runtimeLimits }, replies: [[first, ...chunks]] })
    const r = bare(await f.run())
    expect(report(r)).toBe(rows)
    expect(r.outcome.reason).toEqual({ kind: "error", failure: { code: "INVALID_MODEL_STREAM",
      message: "model adapter emitted an invalid stream chunk: " + message } })
    expect(r.report.modelCalls[0]).toMatchObject({ status: "aborted", reported: {},
      coverage: name === "usage" ? "partial" : "missing" })
  })
}

it.each(["text-delta", "usage"])("records first output and available usage when interrupted on %s", async at => {
  const control = new AbortController()
  const f = await fixture({ slow: true, control, event(e) { if (e.type === at) control.abort(Error("stop")) } })
  const r = await rejected(f.run())
  const late = at === "usage"
  expect(r.report.modelCalls).toMatchObject([{ status: "aborted", reported: late ? total : {},
    coverage: late ? "complete" : "missing" }])
  expect(r.report.modelCalls[0]?.firstOutputMs).toBeGreaterThan(0)
  expect(r.report.usage.reported).toEqual(late ? total : {})
  expect(report(r)).toBe(late ? "aborted OPERATION_FAILED" : "aborted USAGE_MISSING OPERATION_FAILED")
})

it("lists missing usage first when onTurnEnd fails after an interrupted response", async () => {
  const control = new AbortController()
  const f = await fixture({ slow: true, control, event(e) { if (e.type === "text-delta") control.abort(Error("stop")) },
    session: { hooks: { onTurnEnd() { throw Error("hook") } } } })
  const r = await rejected(f.run())
  expect(r.message).toBe("hook")
  expect(report(r, "turn", "model-call", "hook")).toBe(
    "aborted USAGE_MISSING OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED " +
    "turn=total1,aborted1 model-call=total1,aborted1 hook=total2,success1,error1")
})

it.each(["onTurnEnd", "beforeCompletion"])("counts %s as aborted when it cancels and throws", async hook => {
  const control = new AbortController()
  const f = await fixture({ slow: true, control, session: { hooks: { [hook]() {
    control.abort(Error("stop"))
    throw Error("hook")
  } } } })
  const r = await rejected(f.run())
  expect(r.message).toBe("model stream was aborted")
  expect(report(r, "turn", "hook")).toBe(
    "aborted OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED turn=total1,aborted1 hook=total2,success1,aborted1")
})

it.each(["in_progress", "incomplete"])("labels text before a native call marked %s as commentary", async status => {
  const native = { type: "native-tool-call", id: "n", name: "web", content: [], status }
  const f = await fixture({ replies: [round([say("plan"), native])] })
  expect(await f.run()).toMatchObject({ text: "", message: { content: [say("plan", "commentary"), native] } })
  expect(f.events.filter(e => e.type === "assistant-text")).toMatchObject([{ text: "plan", phase: "commentary" }])
})

it("leaves the task incomplete when input queues behind the last image answer", async () => {
  const image = { type: "image", source: { kind: "base64", mediaType: "image/png", data: "AQ==" } }
  const f = await fixture({ slow: true, def: { maxTurns: 1 }, replies: [round([image])],
    event(e) { if (e.type === "usage" && f.model.requests.length === 1) f.session.inject("more") } })
  const r = bare(await f.run())
  expect(r.outcome).toMatchObject({ completed: false, reason: { kind: "completed" } })
  expect(r.message?.content).toEqual([image])
  expect(f.session.hasUnansweredInput()).toBe(true)
})

it.each(["max-tokens", "aborted"] as const)("keeps narration before an unclosed native call on %s", async kind => {
  const finish = kind === "max-tokens" ? { kind } : { kind, failure: { code: "ABORTED", message: "stop" } }
  const f = await fixture({ slow: true, replies: [[first,
    { type: "block-start", index: 1, blockType: "native-tool-call" }, { type: "finish", reason: finish }]] })
  const r = bare(await f.run())
  expect(r.message?.content).toEqual([say("a", "commentary")])
  expect(r.text).toBe("")
  expect(f.events.filter(e => e.type === "text-end")).toMatchObject([{ text: "a", phase: "commentary" }])
  expect(report(r)).toBe(kind === "aborted" ? "aborted USAGE_MISSING ABORTED"
    : "error USAGE_MISSING INVALID_MODEL_STREAM")
})

it("credits usage returned by the adapter's outstanding read during cancellation", async () => {
  const control = new AbortController()
  const f = await fixture({ slow: true, control })
  f.model.beforeChunk = chunk => {
    if (chunk.type === "usage") control.abort(Error("stop"))
  }
  const e = await rejected(f.run())
  expect(e.report.modelCalls).toMatchObject([{ status: "aborted", coverage: "complete", reported: total }])
  expect(e.report.modelCalls[0]?.firstOutputMs).toBeGreaterThan(0)
  expect(e.report.usage.reported).toEqual(total)
  expect(report(e)).toBe("aborted OPERATION_FAILED")
})
