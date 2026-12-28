import { expect, it, vi } from "vitest"
import { batch, fixture, sleep } from "./upgrade-fixture"
import { gate } from "./team-script-fixture.ts"

async function review(delay: boolean) {
  const log: string[] = []
  const approvals = { async request() { log.push("ask"); await sleep(5); return "allow" } }
  const interceptors = [{ name: "review", async before() {
    if (delay) await sleep(15)
    log.push("decide")
    return { kind: "ask", reason: "allow?" }
  } }]
  const f = await fixture({ replies: [batch()], session: { approvals, interceptors },
    event(e) { if (["tool-call", "approval-request", "tool-result"].includes(e.type)) log.push(e.type) } })
  await f.run()
  return log
}

it("announces the tool after asking a broker unless its interceptor is still pending", async () => {
  expect([await review(false), await review(true)]).toMatchInlineSnapshot(`
    [
      [
        "decide",
        "ask",
        "tool-call",
        "approval-request",
        "tool-result",
      ],
      [
        "tool-call",
        "decide",
        "ask",
        "approval-request",
        "tool-result",
      ],
    ]
  `)
})

it("releases a call while the interceptor waits for the consumer with timers frozen", async () => {
  vi.useFakeTimers()
  try {
    const seen = gate()
    const log: string[] = []
    const interceptors = [{ name: "wait", async before() {
      log.push("waiting")
      await seen.passed()
      return { kind: "ask", reason: "allow?" }
    } }]
    const approvals = { async request() { log.push("ask"); return "allow" } }
    const f = await fixture({ replies: [batch()], session: { interceptors, approvals }, event(e) {
      if (e.type === "tool-call") {
        log.push(e.type)
        seen.open()
      }
    } })
    await f.run()
    expect(log).toMatchInlineSnapshot(`
      [
        "waiting",
        "tool-call",
        "ask",
      ]
    `)
  } finally { vi.useRealTimers() }
})

it("opens the permission hook before announcing the call to the reader", async () => {
  const log: string[] = []
  const lifecycleHooks = { PermissionRequest: [{ handler() {
    log.push("permission")
    return { systemMessage: "checking" }
  } }] }
  const approvals = { async request() { log.push("broker"); return "allow" } }
  const interceptors = [{ name: "ask", before() { return { kind: "ask", reason: "check" } } }]
  const f = await fixture({ replies: [batch()], session: { lifecycleHooks, approvals, interceptors },
    event(e) { if (["tool-call", "hook-system-message", "approval-request"].includes(e.type)) log.push(e.type) } })
  await f.run()
  expect(log).toMatchInlineSnapshot(`
    [
      "permission",
      "tool-call",
      "broker",
      "hook-system-message",
      "approval-request",
    ]
  `)
})
