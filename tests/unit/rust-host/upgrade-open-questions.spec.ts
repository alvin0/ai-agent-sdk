import { expect, it } from "vitest"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { batch, call, fixture, report, settle, sleep, tool } from "./upgrade-fixture"
import { listen, question, type Hook } from "./upgrade-direct-fixture"

type React = "abort" | "allow" | "reject" | "never"
type Next = () => unknown

/** A person who has a question open until the abort. */
function person(react: React, log: string[]) {
  let enter!: () => void
  const entered = new Promise<void>(resolve => { enter = resolve })
  const request = (_: unknown, signal?: AbortSignal) => new Promise((resolve, reject) => {
    signal?.addEventListener("abort", () => {
      log.push("signal")
      if (react === "reject") reject(Error("broker"))
      else if (react !== "never") resolve(react)
    }, { once: true })
    enter()
  })
  return { entered, request }
}

const gate = (log: string[]) => ({ name: "gate",
  before: (c: Hook, next: Next) => c.toolName === "ask" ? { kind: "ask", reason: "sure?" } : next(),
  after(c: Hook, r: { error?: { code: string } }, next: Next) {
    log.push("after " + c.toolName + " " + (r.error?.code ?? "ok"))
    return next()
  } })

const reacts = ["abort", "allow", "reject", "never"] as const
// The abort comes in the same turn of the event loop as the question, or later.
const waits = [undefined, 5] as const
const questions = reacts.flatMap(react => waits.map(wait => [react, wait] as const))

it.each(questions)("ends an aborted run whose question is open (%s, %s ms)", async (react, wait) => {
  const log: string[] = [], control = new AbortController(), asked = person(react, log)
  const f = await fixture({ control, def: { mode: "deep-human-in-loop" }, session: { userInput: asked },
    replies: [batch(call("a", "request_user_input", JSON.stringify(question)))] })
  const running = settle(f.run())
  await asked.entered
  if (wait !== undefined) await sleep(wait)
  control.abort()
  const failure = await running
  expect(failure).toMatchObject({ code: "AGENT_RUN_FAILED", message: "This operation was aborted" })
  expect(report(failure as never, "tool", "user-input")).toBe(
    "aborted TOOL_ABORTED OPERATION_FAILED tool=total1,error1 user-input=total1,aborted1")
  const events = f.events.filter(e => /^(tool-|user-input)/.test(e.type))
  expect(events.map(e => e.type)).toEqual(["tool-call", "user-input-request", "user-input-response", "tool-result"])
  expect(events[2]).toMatchObject({ response: "abort" })
  expect(log).toEqual(["signal"])
  expect(await f.session.run("more")).toMatchObject({ text: "ok" })
})

it.each(questions)("ends an aborted run whose approval is open (%s, %s ms)", async (react, wait) => {
  const log: string[] = [], control = new AbortController(), asked = person(react, log)
  const f = await fixture({ control, def: { tools: [tool(() => 1, "ask")] }, replies: [batch(call("a", "ask"))],
    session: { approvals: asked, interceptors: [gate(log)], runtimeLimits: { toolTeardownTimeoutMs: 30 } } })
  const running = settle(f.run())
  await asked.entered
  if (wait !== undefined) await sleep(wait)
  control.abort()
  const failure = await running
  const deaf = react === "never"
  expect(failure).toMatchObject({ code: deaf ? "TOOL_TEARDOWN_TIMEOUT" : "AGENT_RUN_FAILED" })
  expect(report(failure as never, "tool", "user-input")).toBe(deaf
    ? "unknown TOOL_TEARDOWN_TIMEOUT TOOL_TEARDOWN_TIMEOUT OPERATION_TERMINAL_MISSING OPERATION_TERMINAL_MISSING "
      + "tool=total1,unknown1 user-input=total1,unknown1"
    : "aborted " + (react === "reject" ? "OPERATION_FAILED " : "") + "TOOL_ABORTED OPERATION_FAILED "
      + "tool=total1,error1 user-input=total1,aborted1")
})

type Child = "ask" | "request_user_input" | "slow"

/** A program with one nested call. It waits for the call, or it returns while the call is open. */
async function program(name: Child, react: React, leaves = false) {
  const log: string[] = [], control = new AbortController(), asked = person(react, log), children: unknown[] = []
  const slow = tool(() => 1, "slow")
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
    const pending = bridge.call(name, name === "request_user_input" ? question : {})
      .then(reply => { children.push(reply) })
    if (leaves) await asked.entered
    else await pending
    return { logs: [], result: "done" }
  } } })
  const f = await fixture({ control, replies: [batch(call("a", code.name, '{"code":"go"}'))],
    def: { mode: name === "request_user_input" ? "deep-human-in-loop" : "basic", tools: [code, tool(() => 1, "ask"),
      { ...slow, execute: (_: unknown, ctx: { signal: AbortSignal }) => asked.request(_, ctx.signal) }] },
    session: { approvals: asked, userInput: asked, interceptors: [gate(log)],
      runtimeLimits: { toolTeardownTimeoutMs: 30 },
      experimentalPrograms: [{ tool: code.name, allow: [name], maxCalls: 3 }] } })
  return { ...f, log, control, children, code, entered: asked.entered }
}

const closed = (message: string) => [{ ok: false, code: "PROGRAM_CLOSED", message }]

it.each(["ask", "request_user_input", "slow"] as const)("ends an aborted run inside a nested %s", async name => {
  const f = await program(name, "abort")
  const running = settle(f.run())
  await f.entered
  await sleep(5)
  f.control.abort()
  const failure = await running
  expect(failure).toMatchObject({ code: "AGENT_RUN_FAILED" })
  expect(f.children).toEqual(closed("the program was cancelled"))
  // The callbacks behind a body that had started hear that it was cancelled.
  expect(f.log).toEqual(["signal", ...name === "slow" ? ["after slow TOOL_ABORTED"] : [],
    "after " + f.code.name + " TOOL_ABORTED"])
  expect(report(failure as never, "tool", "user-input")).toBe(
    "aborted TOOL_ABORTED TOOL_ABORTED OPERATION_FAILED tool=total2,error1,aborted1"
    + (name === "slow" ? "" : " user-input=total1,aborted1"))
})

it("counts the error of a nested approval that an abort cut off", async () => {
  const f = await program("ask", "reject")
  const running = settle(f.run())
  await f.entered
  await sleep(5)
  f.control.abort()
  expect(report(await running, "user-input")).toBe(
    "aborted OPERATION_FAILED TOOL_ABORTED TOOL_ABORTED OPERATION_FAILED user-input=total1,aborted1")
})

it.each(["ask", "request_user_input", "slow"] as const)("cancels a nested %s that its program leaves", async name => {
  const f = await program(name, "abort", true)
  const r = await settle(f.run())
  expect(r).toMatchObject({ text: "ok" })
  expect(f.children).toEqual(closed("the program has ended"))
  expect(f.log).toEqual(["signal", ...name === "slow" ? ["after slow TOOL_ABORTED"] : [],
    "after " + f.code.name + " ok"])
  // The person left the question, so nobody asks the model for a self-check.
  expect(f.model.requests).toHaveLength(2)
  expect(report(r, "tool")).toBe("success TOOL_ABORTED tool=total2,success1,aborted1")
})

it.each(["ask", "slow"] as const)("fails the run if a nested %s ignores the end of its program", async name => {
  const f = await program(name, "never", true)
  expect(await settle(f.run())).toMatchObject({ code: "TOOL_TEARDOWN_TIMEOUT" })
  expect(f.log).toEqual(["signal"])
})

it("tells the hooks about a nested question that a hook stopped", async () => {
  const seen: string[] = [], children: unknown[] = []
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
    void bridge.call("request_user_input", question).then(reply => { children.push(reply) })
    await sleep(20)
    return { logs: [], result: "done" }
  } } })
  const lifecycleHooks = listen("Notification PostToolUseFailure", (name, input) => {
    seen.push([name, input.toolName, (input.error as { code: string; message: string } | undefined)?.message].join(" "))
    return name === "Notification" ? { continue: false, stopReason: "halt" } : undefined
  })
  const f = await fixture({ def: { mode: "deep-human-in-loop", tools: [code] },
    replies: [batch(call("a", code.name, '{"code":"go"}'))],
    session: { lifecycleHooks, userInput: { request: () => new Promise(() => {}) },
      experimentalPrograms: [{ tool: code.name, allow: ["request_user_input"], maxCalls: 3 }] } })
  expect(await settle(f.run())).toMatchObject({ code: "LIFECYCLE_HOOK_STOP", message: "halt" })
  expect(seen.slice(0, 2)).toEqual(["Notification  ", "PostToolUseFailure request_user_input halt"])
  expect(children).toEqual([{ ok: false, code: "LIFECYCLE_HOOK_STOP", message: "halt" }])
})
