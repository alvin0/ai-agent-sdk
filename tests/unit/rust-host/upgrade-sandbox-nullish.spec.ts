import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { EventEmitter } from "node:events"
import { expect, it, vi } from "vitest"
import { confinedEnv, sandboxSpawnOptions, terminateConfined } from "@alvin0/ai-agent-sdk-sandbox-node"

const env = { PATH: "/bin", TAG: "one", HIDDEN: "two" }

async function grace(graceMs: number | null) {
  const child = Object.assign(new EventEmitter(), { pid: 2147483647, exitCode: null, signalCode: null })
  const signal = vi.spyOn(process, "kill").mockReturnValue(true)
  vi.useFakeTimers()
  try {
    const started = Date.now()
    const pending = terminateConfined(child as never, { graceMs, sweep: false } as never)
    await vi.runAllTimersAsync()
    await pending
    return { elapsed: Date.now() - started, signals: signal.mock.calls.map(call => call[1]) }
  } finally {
    vi.useRealTimers()
    signal.mockRestore()
  }
}

async function sample() {
  const options = [{ detached: null }, { stdin: null }, { detached: false, stdin: "pipe" }, {}]
  const runner = { command: "fake", args: [], env: {}, statusFd: 4 }
  const spawn = options.map(option => {
    const settings = sandboxSpawnOptions(runner as never, { env, ...option } as never)
    return { detached: settings.detached, stdio: settings.stdio,
      frozen: Object.isFrozen(settings) && Object.isFrozen(settings.stdio) }
  })
  const allow = new Set(["TAG"])
  return { spawn, env: confinedEnv({}, { env, allow } as never), normal: await grace(null), immediate: await grace(0) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("uses spawn defaults for null, preserves false and zero, and reads iterable allow lists", async () => {
  const expected = readFileSync(join(dirname(parity), "sandbox_nullish.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
