import { expect, it } from "vitest"
import { defineToolSource } from "@alvin0/ai-agent-sdk-core/tools"
import { batch, fixture, tool } from "./upgrade-fixture"

it("delivers background replies after refreshing lifecycle methods", async () => {
  let release!: () => void
  const gate = new Promise<void>(resolve => { release = resolve })
  const lifecycleHooks = { Stop: [{ async: true, handler: async () => {
    await gate
    return { systemMessage: "notice" }
  } }] }
  const f = await fixture({ runtime: true, session: { lifecycleHooks } })
  await f.run("first")
  release()
  await f.run("second")
  expect(f.events.filter(e => e.type === "hook-system-message").map(e => e.type)).toMatchInlineSnapshot(`
    [
      "hook-system-message",
    ]
  `)
})

it("keeps interceptors callable with a runtime tool source and lifecycle hooks", async () => {
  const log: string[] = []
  const session = {
    toolSources: [defineToolSource({ id: "s", snapshot: () => ({ revision: "1", tools: [tool()] }) })],
    interceptors: [{ name: "inspect", async before(_: unknown, next: () => Promise<unknown>) {
      log.push("before")
      return next()
    } }],
    lifecycleHooks: { PostToolUse: [{ handler() { log.push("after") } }] },
  }
  const f = await fixture({ runtime: true, def: { tools: [] }, session, replies: [batch()] })
  await f.run("first")
  expect(log).toMatchInlineSnapshot(`
    [
      "before",
      "after",
    ]
  `)
})
