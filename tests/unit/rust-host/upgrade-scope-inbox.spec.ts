import { readFileSync } from "node:fs"
import { join, dirname } from "node:path"
import { expect, it } from "vitest"
import { fixture, answer, sleep } from "./upgrade-fixture"
import { direct } from "./upgrade-direct-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const config = { provider: "p", model: "gpt-6-luna" }

async function exchange(from: string, to: string, reset: boolean) {
  let release = () => {}
  let count = 0
  let signal: AbortSignal | undefined
  const pending = new Promise<void>(resolve => { release = resolve })
  const lifecycleHooks = { UserPromptSubmit: [{ async: true, async handler(input: { signal: AbortSignal }) {
    if (++count !== 1) return {}
    signal = input.signal
    await pending
    return { additionalContext: "report from the first hook" }
  } }] }
  const owner = await fixture({ session: { lifecycleHooks } })
  const { session } = owner
  if (!("lifecycle" in session)) throw Error("scope required")
  const { lifecycle } = session
  async function invoke(kind: string) {
    if (kind === "session") {
      await owner.run("hi")
      return owner.model.requests.at(-1)?.messages
    }
    const turn = direct("runAgent", [answer()])
    const lifecycleScope = lifecycle.createScope(new AbortController().signal)
    await turn.run({ config, lifecycleScope })
    return turn.model.requests.at(-1)?.messages
  }
  await invoke(from)
  if (reset) await session.reset()
  const aborted = signal?.aborted
  release()
  await sleep(10)
  const messages = await invoke(to)
  const received = JSON.stringify(messages).includes("report from the first hook")
  return { count, aborted, settled: signal?.aborted, received }
}

it("shares the session inbox across scopes and retires its pending work at reset", async () => {
  const observed = []
  for (const reset of [false, true]) {
    observed.push(await exchange("direct", "session", reset),
      await exchange("session", "direct", reset), await exchange("direct", "direct", reset))
  }
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "scope_inbox.json"), "utf8"))
  expect(observed).toEqual(expected)
})
