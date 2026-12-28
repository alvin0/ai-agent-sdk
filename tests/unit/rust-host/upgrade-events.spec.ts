import { expect, it } from "vitest"
import { answer as textReply, batch, fail, fixture, rejected } from "./upgrade-fixture"

const start = "agent-start span-start turn-start "
const step = "span-start step-start "
const answer = step + "text-delta usage text-end span-end step-end assistant-message assistant-text "
const end = "span-end turn-end agent-end"
const failed = step + "span-end step-end "
const tools = step + "usage span-end assistant-message span-start tool-call tool-result span-end step-end "

it.each([
  ["plain", [], answer], ["tool", [batch()], tools + answer], ["failed", [fail()], failed],
] as const)("delivers the complete %s event sequence", async (_, replies, middle) => {
  const f = await fixture({ replies: [...replies] })
  await f.run()
  expect(f.types()).toBe(start + middle + end)
})

it.each([
  ["assistant-text", start + answer + end], ["turn-end", start + answer + end], ["agent-end", start + answer + end],
  ["step-start", "turn-start step-start step-end error"],
  ["tool-call", "turn-start step-start assistant-message tool-call tool-result step-end error"],
])("aborting at %s completes event delivery", async (at, expected) => {
  const runtime = at === "step-start" || at === "tool-call"
  const control = new AbortController()
  const f = await fixture({ runtime, control, replies: runtime ? [batch()] : [],
    event(e) { if (e.type === at) control.abort() } })
  const error = await rejected(f.run())
  expect(error.report.status).toBe("aborted")
  expect(f.types()).toBe(expected)
})

it.each(["assistant-text", "step-end"])("delivers input injected at %s to the next request", async at => {
  let sent = false
  const f = await fixture({ replies: at === "step-end" ? [batch()] : [], event(e) {
    if (!sent && e.type === at) {
      sent = true
      f.session.inject("follow up")
    }
  } })
  await f.run()
  if (at === "assistant-text") {
    expect(f.model.requests).toHaveLength(1)
    expect(f.session.hasUnansweredInput()).toBe(true)
    await f.session.runPending()
  }
  const inputs = f.model.requests.map(r => r.messages.filter(m => m.role === "user")
    .flatMap(m => m.content).filter(b => b.type === "text" && b.text === "follow up"))
  expect(inputs).toEqual([[], [{ type: "text", text: "follow up" }]])
})

it.each(["retry", "fail", "recover"])("delivers request failure events for %s", async action => {
  const calls: string[] = []
  const partial = { type: "text-delta", index: 0, text: "partial" } as const
  const reply = action === "retry" ? [partial, ...fail(true)] : fail(true)
  const f = await fixture({ replies: [() => {
    calls.push("request")
    return reply
  }, () => {
    calls.push("retry")
    return textReply()
  }], session: { hooks: {
    onRequestError: ({ failure }: { failure: { code: string } }) => {
      calls.push(failure.code)
      return action === "retry" ? "retry" : "fail"
    },
    ...action === "recover" ? { onTerminalRecovery: () => "recover" } : {},
  } } })
  await f.run()
  expect(calls).toEqual(action === "retry" ? ["request", "SERVER", "retry"] : ["request", "SERVER"])
  const extra = { retry: answer, recover: "assistant-message assistant-text ", fail: "" }[action] ?? ""
  const first = action === "retry" ? step + "text-delta text-end span-end step-end " : failed
  expect(f.types()).toBe(start + first + extra + end)
  if (action === "recover") expect(f.events.at(-4)).toMatchObject({ timing: "standalone", text: "recover" })
})

it("flags only the forced last step", async () => {
  const f = await fixture({ def: { maxTurns: 1 }, replies: [batch()] })
  await f.run()
  expect(f.events.filter(e => e.type === "step-start").map(e => e.forcedFinal)).toEqual([undefined, true])
})

it("reports a chat failure without charging a model call for oversized requests", async () => {
  const f = await fixture({ session: { runtimeLimits: { maxModelRequestBytes: 10 } } })
  const r = await f.run()
  expect(r.report.operationCounts["model-call"].total).toBe(0)
  expect(r.report.modelCalls).toEqual([])
  expect(f.events.filter(e => e.type === "span-start").at(-1)).toMatchObject({ kind: "chat" })
  expect(f.events.find(e => e.type === "span-end")).toMatchObject({ status: "error",
    error: { type: "ModelError", code: "MODEL_REQUEST_TOO_LARGE",
      message: "model request exceeds the 10-byte limit" } })
})
