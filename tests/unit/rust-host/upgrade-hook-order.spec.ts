import { expect, it } from "vitest"
import { batch, fixture, sleep, type Event } from "./upgrade-fixture"

const hooks = ["SessionStart", "UserPromptSubmit", "PreToolUse", "PermissionRequest", "Notification",
  "PermissionDenied", "PostToolUse"]

async function order(ask: boolean, slow: boolean, delayHook = "") {
  const log: string[] = []
  const lifecycleHooks = Object.fromEntries(hooks.map(name => [name, [{ async handler() {
    if (name === delayHook) await sleep(15)
    log.push(name)
    return { systemMessage: name }
  } }]]))
  async function before(_: unknown, next: () => unknown) {
    if (slow) await sleep(15)
    log.push("decide")
    return ask ? { kind: "ask", reason: "allow?" } : next()
  }
  function event(e: Event & { message?: unknown }) {
    if (e.type === "hook-system-message") log.push("!" + String(e.message))
    if (["tool-call", "approval-request", "tool-result"].includes(e.type)) log.push(e.type)
  }
  const approvals = { async request() { log.push("broker"); return "deny" } }
  const f = await fixture({ replies: [batch()], session: { lifecycleHooks, approvals,
    interceptors: [{ name: "review", before }] }, event })
  await f.run()
  return log
}

it("publishes each admission message before the next hook, even with a slow interceptor", async () => {
  expect(await order(false, true)).toMatchInlineSnapshot(`
    [
      "SessionStart",
      "!SessionStart",
      "UserPromptSubmit",
      "!UserPromptSubmit",
      "PreToolUse",
      "!PreToolUse",
      "tool-call",
      "decide",
      "PostToolUse",
      "!PostToolUse",
      "tool-result",
    ]
  `)
})

it("publishes a call while a slow PreToolUse is still waiting", async () => {
  const log = await order(false, true, "PreToolUse")
  expect(log).toMatchInlineSnapshot(`
    [
      "SessionStart",
      "!SessionStart",
      "UserPromptSubmit",
      "!UserPromptSubmit",
      "tool-call",
      "PreToolUse",
      "!PreToolUse",
      "decide",
      "PostToolUse",
      "!PostToolUse",
      "tool-result",
    ]
  `)
})

it("publishes permission and notification messages before the approval event", async () => {
  const log = await order(true, true)
  expect(log.filter(word => word.startsWith("!") || word.includes("-"))).toMatchInlineSnapshot(`
    [
      "!SessionStart",
      "!UserPromptSubmit",
      "!PreToolUse",
      "tool-call",
      "!PermissionRequest",
      "!Notification",
      "approval-request",
      "!PermissionDenied",
      "tool-result",
    ]
  `)
  expect(log.indexOf("!PermissionRequest")).toBeLessThan(log.indexOf("broker"))
})

it("opens the approval notice before handing the permission message to the reader", async () => {
  expect(await order(true, false)).toMatchInlineSnapshot(`
    [
      "SessionStart",
      "!SessionStart",
      "UserPromptSubmit",
      "!UserPromptSubmit",
      "PreToolUse",
      "decide",
      "!PreToolUse",
      "PermissionRequest",
      "tool-call",
      "Notification",
      "!PermissionRequest",
      "broker",
      "!Notification",
      "PermissionDenied",
      "approval-request",
      "!PermissionDenied",
      "tool-result",
    ]
  `)
})
