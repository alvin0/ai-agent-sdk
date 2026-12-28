import { expect, it } from "vitest"
import { answer, batch, fixture } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

function methods(log: string[]) {
  const hooks = { beforeStep() { log.push("old") } }
  const interceptor = {
    name: "policy",
    async before() { log.push("old before"); return { kind: "allow" as const } },
    async around(_: unknown, next: () => Promise<unknown>) { log.push("old around"); return next() },
    async after() { log.push("old after"); return { kind: "accept" as const } },
  }
  const lifecycleHooks = { Stop: [{ handler() { log.push("stop") } }] }
  function update() {
    Object.assign(hooks, {
      beforeStep() { log.push(this === hooks ? "step" : "other") },
      beforeCompletion() { log.push("check") },
      onTurnEnd() { log.push("end") },
    })
    Object.assign(interceptor, {
      async before() { log.push(this === interceptor ? "before" : "other"); return { kind: "allow" } },
      async around(_: unknown, next: () => Promise<unknown>) { log.push(this === interceptor ? "around" : "other")
        return next() },
      async after() { log.push(this === interceptor ? "after" : "other"); return { kind: "accept" } },
    })
    lifecycleHooks.Stop.push({ handler() { log.push("stop2") } })
    Object.assign(lifecycleHooks, { PostToolUse: [{ handler() { log.push("post") } }] })
  }
  return { hooks, update, session: { hooks, interceptors: [interceptor], lifecycleHooks } }
}

it("uses current hook and interceptor methods in sessions", async () => {
  const rows = []
  for (const previous of [false, true]) {
    const log: string[] = []
    const { update, session } = methods(log)
    const f = await fixture({ session, replies: previous ? [answer(), batch()] : [batch()] })
    if (previous) await f.run("before")
    update()
    await f.run("after")
    rows.push(log)
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "step",
        "before",
        "around",
        "after",
        "post",
        "step",
        "check",
        "stop",
        "stop2",
        "end",
      ],
      [
        "old",
        "stop",
        "step",
        "before",
        "around",
        "after",
        "post",
        "step",
        "check",
        "stop",
        "stop2",
        "end",
      ],
    ]
  `)
})

it("looks up a replacement before the next tool call in the same run", async () => {
  const rows = []
  for (const entry of entries) {
    const log: string[] = []
    const { session } = methods(log)
    const f = direct(entry, [() => {
      session.interceptors[0]!.before = async () => { log.push("current"); return { kind: "allow" } }
      return batch()
    }])
    await f.run({ interceptors: session.interceptors })
    rows.push(log)
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "current",
        "old around",
        "old after",
      ],
      [
        "current",
        "old around",
        "old after",
      ],
    ]
  `)
})
