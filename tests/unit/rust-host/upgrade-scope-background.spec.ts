import { readFileSync } from "node:fs"
import { join, dirname } from "node:path"
import { expect, it } from "vitest"
import { fixture, answer, sleep } from "./upgrade-fixture"
import { direct } from "./upgrade-direct-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const config = { provider: "p", model: "gpt-6-luna" }

async function deferred() {
  let release = () => {}
  let count = 0
  const pending = new Promise<void>(resolve => { release = resolve })
  const lifecycleHooks = { UserPromptSubmit: [{ async: true, async handler() {
    if (++count !== 1) return {}
    await pending
    return { additionalContext: "reported later" }
  } }] }
  const { session } = await fixture({ session: { lifecycleHooks } })
  if (!("lifecycle" in session)) throw Error("scope required")
  const lifecycleScope = session.lifecycle.createScope(new AbortController().signal)
  const observed = []
  for (let i = 0; i < 3; ++i) {
    const { model, run } = direct("runAgent", [answer()])
    await run({ config, lifecycleScope })
    observed.push(model.requests.some(r => JSON.stringify(r.messages).includes("reported later")))
    release()
    await sleep(5)
  }
  return { count, observed }
}

it("delivers a late answer on the next invocation of its scope, once", async () => {
  const actual = await deferred()
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "scope_background.json"), "utf8"))
  expect(actual).toEqual(expected)
})
