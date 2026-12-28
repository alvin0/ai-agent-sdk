import { it, expect } from "vitest"
import { fixture, sleep } from "./upgrade-fixture"

it("records start and prompt handlers in admission order under their run", async () => {
  let entered = 0
  const start = { async handler() { entered = Date.now(); await sleep(20) } }
  const f = await fixture({ runtime: true, session: { lifecycleHooks: {
    SessionStart: [start], UserPromptSubmit: [{ handler() {} }],
  } } })
  await f.run()
  await f.session.close()
  const starts = f.records.filter(record => record.phase === "start")
  const root = starts.find(record => record.name === "sdk.agent.run")
  const time = Date.parse((root as unknown as { occurredAt: string }).occurredAt)
  expect([time <= entered, starts.slice(0, 6).map(r => r.data?.name ?? r.name)]).toMatchInlineSnapshot(`
    [
      true,
      [
        "sdk.agent.run",
        "SessionStart#0",
        "sdk.skill.operation",
        "UserPromptSubmit#0",
        "sdk.memory.operation",
        "sdk.agent.turn",
      ],
    ]
  `)
})
