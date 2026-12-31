import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { HookHandlerError, httpHook } from "@alvin0/ai-agent-sdk-hooks-node"
import { answer, batch, fixture, sleep } from "./upgrade-fixture"

async function failure(reason: Error) {
  const hook = httpHook({ url: "http://127.0.0.1:1/hooks", fetch: async () => { throw reason } })
  try {
    await hook({ hookEventName: "SessionStart", signal: new AbortController().signal, source: "startup" })
    throw new Error("HTTP hook accepted a failed request")
  } catch (error) {
    if (!(error instanceof HookHandlerError)) throw error
    return [error === reason, error.message]
  }
}

async function exercise() {
  const durations: boolean[] = []
  const trace: string[] = []
  const f = await fixture({
    replies: [batch(), answer()],
    session: {
      interceptors: [{ name: "pause", async after() {
        await sleep(300)
        trace.push("after")
        return { kind: "accept" }
      } }],
      lifecycleHooks: { PostToolUse: [{ handler({ durationMs }: { durationMs: number }) {
        trace.push("hook")
        durations.push(durationMs >= 0 && durationMs < 100)
      } }] },
    },
  })
  await f.run()
  return { durations, trace, failures: [
    await failure(new Error("internal details")),
    await failure(new HookHandlerError("explicit failure")),
  ] }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "hook_errors.json"), "utf8"))
it("isolates HTTP failures and excludes result interceptors from the tool duration", async () => {
  expect(await exercise()).toEqual(expected)
})
