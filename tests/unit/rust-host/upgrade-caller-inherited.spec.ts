import { expect, it } from "vitest"
import { batch, fixture } from "./upgrade-fixture"

it("reads new lifecycle registrations through inherited getters", async () => {
  class Count {
    #calls = 0
    get calls() { return this.#calls }
    handler() { this.#calls++ }
  }
  const before = new Count()
  const stop = new Count()
  class Hooks {
    get PreToolUse() { return [before] }
    get Stop() { return [stop] }
  }
  const f = await fixture({ replies: [batch()], session: { lifecycleHooks: new Hooks() } })
  await f.run()
  expect([before.calls, stop.calls]).toMatchInlineSnapshot(`
    [
      1,
      1,
    ]
  `)
})
