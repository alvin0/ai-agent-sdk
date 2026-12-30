import { expect, it } from "vitest"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { defineTool, ToolError } from "@alvin0/ai-agent-sdk-core/tools"
import { batch, call, fixture, settle, sleep } from "./upgrade-fixture"
import { listen, question, type Hook } from "./upgrade-direct-fixture"

function broker(mode: string, order: string[], ask: boolean) {
  return async function request() {
    order.push("broker")
    await sleep(5)
    if (mode.endsWith("throw")) throw Error("broker broke")
    if (mode.endsWith("abort")) return "abort"
    if (mode.endsWith("timeout")) return new Promise(() => {})
    if (mode.endsWith("wrong")) return { nonsense: 1 }
    if (ask) return { answers: { q: { answers: ["A"] } } }
    return mode.endsWith("deny") ? "deny" : "allow"
  }
}

function childTool(mode: string, calls: string[]) {
  return defineTool({ name: "child", description: "child", parameters: { type: "object" },
    ...mode === "exempt" ? { budgetExempt: true as const } : {},
    async execute(_, ctx) {
      calls.push("body")
      if (mode === "fatal") throw ToolError.fatal("fatal child", "FATAL")
      if (mode === "conclude") ctx.concludeTurn()
      await sleep(5)
      return 7
    } })
}

async function program(mode: string) {
  const ask = mode.startsWith("question")
  const name = ask ? "request_user_input" : "child"
  const order: string[] = [], posts: Hook[] = [], children: unknown[] = []
  const calls: string[] = []
  let started!: () => void
  const ready = new Promise<void>(resolve => { started = resolve })
  const child = childTool(mode, calls)
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
    const pending = bridge.call(name, ask ? question : {})
    if (mode === "left" || mode === "late") {
      void pending.catch(() => {})
      await ready
      calls.push("return")
    } else {
      children.push(await pending)
      if (mode === "twice") children.push(await bridge.call(name, {}))
    }
    return { logs: [], result: "done" }
  } } })
  const lifecycleHooks = listen("PreToolUse PostToolUse PermissionRequest Notification", (k, i) => {
    if (k === "PostToolUse") posts.push({ ...i, result: { ...i.result } })
    if (k === "PermissionRequest" || k === "Notification") order.push(i.notificationType ?? k)
    if (mode === "stop" && k === "PreToolUse" && i.toolName === name) return { continue: false, stopReason: "halt" }
    return undefined
  })
  const request = broker(mode, order, ask)
  const f = await fixture({ def: { mode: ask ? "deep-human-in-loop" : "basic", tools: [child, code] },
    replies: [batch(call("a", code.name, '{"code":"go"}'))], slow: true,
    event(e) { if (e.type.endsWith("-request")) order.push(e.type) },
    session: { lifecycleHooks, approvals: { request }, userInput: { request },
      runtimeLimits: { userInputTimeoutMs: mode.endsWith("timeout") ? 40 : 2000 },
      experimentalPrograms: [{ tool: code.name, allow: [name], maxCalls: 3 }],
      interceptors: [{ name: "gate",
        before(c: Hook, next: () => unknown) {
          return mode.startsWith("approval") && c.toolName === name ? { kind: "ask", reason: "check" } : next()
        },
        async around(c: Hook, next: () => unknown) {
          if (!["left", "late"].includes(mode) || c.toolName !== name) return next()
          calls.push("around")
          if (mode === "late") {
            started()
            await sleep(15)
          }
          const result = await next()
          started()
          if (mode === "left") await sleep(15)
          calls.push("after")
          return result
        },
      }] } })
  const r = await settle(f.run())
  return { ...f, r, children, calls, posts, order }
}

const answers = { answers: { q: { answers: ["A"] } } }
const success = (value: unknown) => ({ ok: true, value, schema: "unchecked" })
const timeout = { answered: false, reason: "The user did not answer within 0 seconds. Continue without their " +
  "answer: state the assumption you make for each open question, and do not ask the same questions again in this run." }

it.each([
  ["answer", answers, success(answers)],
  ["abort", "abort", success({ aborted: true })],
  ["timeout", "abort", success(timeout)],
  ["wrong", { nonsense: 1 }, { ok: false, code: "TOOL_FAILED",
    message: "the user-input broker returned the response has no answers" }],
  ["throw", undefined, { ok: false, code: "TOOL_FAILED", message: "broker broke" }],
] as const)("a nested question returns the broker's %s result to the program", async (mode, response, expected) => {
  const f = await program("question-" + mode)
  expect(f.order).toEqual(["broker", "user-input-requested", "user-input-request",
    ...mode === "abort" ? [] : ["budget-warning"]])
  expect(f.children).toEqual([expected])
  const events = f.events.filter(e => /^(tool-|user-input)/.test(e.type))
  expect(events.map(e => e.type)).toEqual(["tool-call", "user-input-request",
    ...mode === "throw" ? [] : ["user-input-response"], "tool-result"])
  expect(events[1]).toMatchObject({ request: { ...question, isBlocking: true } })
  if (response !== undefined) expect(events[2]).toMatchObject({ response })
  const reason = mode === "abort" ? { kind: "concluded-by-tool", toolName: "request_user_input" }
    : { kind: "completed" }
  expect(f.r).toMatchObject({ outcome: { toolCalls: 1, reason } })
})

it.each([
  ["allow", success(7)],
  ["deny", { ok: false, code: "TOOL_DENIED", message: "check" }],
  ["abort", { ok: false, code: "TOOL_ABORTED", message: "the turn was withdrawn while awaiting approval" }],
  ["throw", { ok: false, code: "TOOL_FAILED", message: "broker broke" }],
] as const)("a nested approval publishes one request and handles %s", async (mode, expected) => {
  const f = await program("approval-" + mode)
  expect(f.order).toEqual(["PermissionRequest", "approval-pending", "broker", "approval-request"])
  expect(f.events.filter(e => /^(tool-|approval)/.test(e.type)).map(e => e.type))
    .toEqual(["tool-call", "approval-request", "tool-result"])
  expect(f.events.find(e => e.type === "approval-request")).toMatchObject({
    request: { toolName: "child", reason: "check" },
  })
  expect(f.children).toEqual([expected])
  expect(f.calls).toEqual(mode === "allow" ? ["body"] : [])
  if (mode === "allow" || mode === "deny") {
    expect(f.r).toMatchObject({ outcome: { toolCalls: mode === "allow" ? 2 : 1 }, text: "ok" })
  } else expect(f.r).toMatchObject({ code: expected.code, message: expected.message })
})

it.each([["once", 2], ["twice", 3], ["exempt", 1]] as const)(
  "PostToolUse times each nested call and the outcome charges the right count for %s", async (mode, toolCalls) => {
    const f = await program(mode)
    expect(f.r).toMatchObject({ outcome: { toolCalls } })
    expect(f.posts.map(i => i.toolName)).toEqual(mode === "twice" ? ["child", "child", "run_code"]
      : ["child", "run_code"])
    for (const i of f.posts) expect(i.durationMs).toBeGreaterThan(0)
  })

it.each([["fatal", "FATAL", "fatal child"], ["stop", "LIFECYCLE_HOOK_STOP", "halt"]])(
  "a nested %s failure closes all error spans and records the program result", async (mode, code, message) => {
    const f = await program(mode)
    const error = { code, message }
    expect(f.r).toMatchObject(error)
    expect(f.children).toEqual([{ ok: false, ...error }])
    expect(f.calls).toEqual(mode === "fatal" ? ["body"] : [])
    const result = { isError: true, error, content: [{ type: "text", text: "[" + code + "] " + message }] }
    expect(f.events.filter(e => e.type === "tool-result")).toMatchObject([{ result }])
    const spans = f.events.filter(e => e.type === "span-end" && e.error)
    expect(spans).toHaveLength(3)
    for (const span of spans) expect(span).toMatchObject({ status: "error", error })
    const history = f.session.snapshot().history.entries
    expect(history.map(row => row.event.kind)).toEqual(["user", "user", "assistant", "tool-call", "tool-result"])
    expect(history.at(-1)?.event).toMatchObject({ callId: "a", result })
  })

it("a program that returns during around cleanup waits for the interceptor", async () => {
  const f = await program("left")
  expect(f.calls).toEqual(["around", "body", "return", "after"])
  expect(f.r).toMatchObject({ outcome: { toolCalls: 2 }, text: "ok" })
  expect(f.posts.map(i => i.toolName)).toEqual(["run_code"])
  expect(f.events.filter(e => e.error?.code === "TOOL_ABORTED")).toMatchObject([
    { type: "span-end", status: "aborted" },
  ])
})

it("names the concluding child without marking the program result as concluding in PostToolUse", async () => {
  const f = await program("conclude")
  expect(f.r).toMatchObject({ outcome: { toolCalls: 2, reason: { kind: "concluded-by-tool", toolName: "child" } } })
  expect(f.model.requests).toHaveLength(1)
  expect(f.posts.map(i => [i.toolName, Reflect.get(i.result!, "concludesTurn")])).toEqual([
    ["child", true], ["run_code", undefined],
  ])
})

it("a child already in an around interceptor finishes after the program returns", async () => {
  const f = await program("late")
  expect(f.calls).toEqual(["around", "return", "body", "after"])
  expect(f.r).toMatchObject({ outcome: { toolCalls: 2 }, text: "ok" })
  expect(f.posts.map(i => i.toolName)).toEqual(["run_code"])
  expect(f.events.filter(e => e.error?.code === "TOOL_ABORTED")).toMatchObject([
    { type: "span-end", status: "aborted" },
  ])
})
