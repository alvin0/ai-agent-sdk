import { expect, it } from "vitest"
import { UNCHANGED_ANSWER_MARKER as marker } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, bare, batch, call, fixture, say, sleep } from "./upgrade-fixture"
import { direct, listen, question } from "./upgrade-direct-fixture"

const submit = batch(call("s", "submit_result", '{"summary":"s","evidence":["e"]}'))
const ask = batch(call("q", "request_user_input", JSON.stringify(question)))
const response = { answers: { q: { answers: ["A"] } } }
const def = { mode: "deep", maxTurns: 6 }

it.each(["deep", "deep-human-in-loop"])("%s exposes control calls only to lifecycle and checkpoint hooks",
  async mode => {
    const hooks: string[] = [], checkpoints: string[] = [], intercepted: string[] = []
    type Context = { toolName: string }
    const f = await fixture({ def: { ...def, mode }, slow: true,
      replies: [batch(), ask, answer("draft"), submit, answer("final")],
      session: { userInput: { async request() { return response } },
        lifecycleHooks: listen("PreToolUse PostToolUse", (k, i) => { hooks.push(k + "/" + i.toolName) }),
        hooks: { checkpoint(c: { kind: string; call?: Context }) {
          if (c.kind === "before-tool-dispatch") checkpoints.push(c.call!.toolName)
        } },
        interceptors: [{ name: "app",
          before(c: Context, next: () => unknown) { intercepted.push("before/" + c.toolName); return next() },
          around(c: Context, next: () => unknown) { intercepted.push("around/" + c.toolName); return next() },
          after(c: Context, _: object, next: () => unknown) { intercepted.push("after/" + c.toolName); return next() },
        }] } })
    expect((await f.run()).text).toBe("final")
    expect(checkpoints).toEqual(["t", "request_user_input", "submit_result"])
    expect(hooks).toEqual(checkpoints.flatMap(n => ["PreToolUse/" + n, "PostToolUse/" + n]))
    expect(intercepted).toEqual(["before/t", "around/t", "after/t"])
  })

it("explains an invalid submission to the model and accepts the correction", async () => {
  const f = await fixture({ def, replies: [answer("draft"), batch(call("b", "submit_result", '{"summary":1}')),
    submit, answer("final")] })
  expect((await f.run()).text).toBe("final")
  const message = "invalid arguments: summary must be a non-empty string"
  expect(f.events.find(e => e.type === "tool-result")).toMatchObject({ dispatched: false,
    result: { isError: true, error: { code: "INVALID_ARGUMENTS", message },
      content: [say("[INVALID_ARGUMENTS] " + message)] } })
})

it.each(["corrected", marker])(
  "replaces the draft with the visible answer for %s", async reply => {
    const f = await fixture({ def, replies: [answer("draft"), submit, answer(reply)] })
    const r = bare(await f.run())
    const text = reply === marker ? "draft" : reply
    expect(r.text).toBe(text)
    const source = reply === marker ? { kind: "app", producer: "deep-mode-kept-answer" }
      : { kind: "model", provider: "p", model: "test" }
    const replacements = f.events.filter(e => e.type === "assistant-replacement")
    expect(replacements).toHaveLength(1)
    const draft = f.events.find(e => e.type === "assistant-message") as { message?: { id: string } }
    expect(draft.message?.id).toBeTruthy()
    expect(replacements[0]).toMatchObject({ fromMessageId: draft.message?.id,
      message: { id: r.message?.id, source, content: [say(text, "final-answer")] } })
    expect(f.events.slice(-6).map(e => e.type)).toEqual(["assistant-replacement", "assistant-message",
      "assistant-text", "span-end", "turn-end", "agent-end"])
  })

it.each(["deep", "deep-human-in-loop"])("%s opens the question before notifying hooks and the reader", async mode => {
  const order: string[] = []
  let resolve!: (value: typeof response) => void
  const pending = new Promise<typeof response>(done => { resolve = done })
  const f = await fixture({ def: { ...def, mode }, replies: [ask, answer("draft"), submit, answer("done")],
    slow: true, session: {
      userInput: { request() { order.push("broker"); return pending } },
      lifecycleHooks: listen("Notification", async (_, i) => { await sleep(5); order.push(i.notificationType!) }),
    }, event(e) {
      if (e.type === "user-input-request") { order.push(e.type); resolve(response) }
    } })
  expect((await f.run()).text).toBe("done")
  expect(order).toEqual(["broker", "user-input-requested", "user-input-request"])
  expect(f.events.filter(e => e.type.startsWith("user-input")).map(e => e.type))
    .toEqual(["user-input-request", "user-input-response"])
})

it.each(["allow", "deny"])("asks permission and notifies before opening approval for %s", async decision => {
  const order: string[] = []
  let resolve!: (value: string) => void
  const pending = new Promise<string>(done => { resolve = done })
  const f = await fixture({ replies: [batch()], slow: true, session: {
    interceptors: [{ name: "gate", before: () => ({ kind: "ask", reason: "check" }) }],
    approvals: { request() { order.push("broker"); return pending } },
    lifecycleHooks: listen("PermissionRequest Notification", async (k, i) => {
      await sleep(5)
      order.push(i.notificationType ?? k)
    }),
  }, event(e) {
    if (e.type === "approval-request") { order.push(e.type); resolve(decision) }
  } })
  await f.run()
  expect(order).toEqual(["PermissionRequest", "approval-pending", "broker", "approval-request"])
  expect(f.events.find(e => e.type === "tool-result")?.result).toMatchObject({ isError: decision === "deny" })
})

it.each([1, 6])("deep mode reports the correct terminal hook at maxTurns %i", async maxTurns => {
  const seen: unknown[] = []
  const f = await fixture({ def: { ...def, maxTurns },
    replies: maxTurns === 1 ? [batch()] : [batch(), answer("draft"), submit, answer("final")],
    session: { lifecycleHooks: listen("Stop Notification", (k, i) => {
      seen.push([k, i.step, i.notificationType, i.message, i.reason])
    }) } })
  const r = bare(await f.run())
  expect(r.outcome.steps).toBe(maxTurns === 1 ? 3 : 4)
  expect(seen).toEqual(maxTurns === 1
    ? [["Notification", 3, "budget-warning", "Run budget exhausted: steps", undefined]]
    : [["Stop", 4, undefined, undefined, { kind: "completed" }]])
})

it("keeps surrounding prose without replacing the draft for an embedded marker", async () => {
  const f = await fixture({ def, replies: [answer("draft"), submit, answer("quoted " + marker + " here")] })
  const r = bare(await f.run())
  expect(r.text).toBe("quoted  here")
  expect(r.message?.content).toEqual([say("quoted  here", "final-answer")])
  expect(f.events.filter(e => e.type === "assistant-replacement")).toEqual([])
})

it("runTurn preserves a literal marker inside a text reply", async () => {
  const text = "quoted " + marker + " here"
  const f = direct("runTurn", [answer(text)])
  expect(await f.run()).toMatchObject({ text })
  expect(f.history.messages().at(-1)?.content).toEqual([say(text, "final-answer")])
})

it("runAgent takes a quoted marker out of the text and its deltas", async () => {
  const f = direct("runAgent", [answer("quoted " + marker + " here")])
  expect(await f.run()).toMatchObject({ text: "quoted  here" })
  expect(f.events.filter(e => e.type === "text-delta").map(e => e.text).join("")).toBe("quoted  here")
})
