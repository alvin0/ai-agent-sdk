import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, type AgentSession } from "@alvin0/ai-agent-sdk-core/agent"
import { sleep } from "./upgrade-fixture"

type Mode = "slow" | "once" | "never" | "errors"

function recording(mode: Mode) {
  const notices: [string, number][] = []
  const pending = new Promise<void>(() => {})
  function onEvent(event: { type: string }) {
    notices.push([event.type, performance.now()])
    if (mode === "never") return pending
    if (mode === "slow" || notices.length === 1) return sleep(30)
    if (mode === "errors" && notices.length === 2) throw new Error("throw after timeout")
    if (mode === "errors" && notices.length === 3) return Promise.reject(new Error("reject after timeout"))
    return undefined
  }
  return { notices, onEvent }
}

function open(maxEvents: number) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Complete." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  return defineAgent({
    id: "observer-timeout", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Answer the work request.", compaction: false,
  }).createSession({ registry, runtimeLimits: { observerTimeoutMs: 10 }, eventBufferLimits: { maxEvents } })
}

async function read(session: AgentSession, callback: ReturnType<typeof recording>, events: string[]) {
  const handle = session.stream("Report.", { onEvent: callback.onEvent })
  for await (const event of handle) events.push(event.type)
  return handle.result
}

async function observe(mode: Mode, stream: boolean, maxEvents = 64) {
  const session = open(maxEvents)
  const callback = recording(mode)
  const events: string[] = []
  try {
    const result = stream ? read(session, callback, events) : session.run("Report.", { onEvent: callback.onEvent })
    const end = result.then(
      answer => ({ text: answer.text, at: performance.now() }),
      error => ({ error: String(error), code: error.code, at: performance.now() }),
    )
    await vi.advanceTimersByTimeAsync(500)
    return { mode, stream, notices: callback.notices, events, end: await end }
  } finally { await session.close() }
}

async function sample() {
  const rows = []
  for (const mode of ["slow", "once", "never", "errors"] as const) {
    for (const stream of [false, true]) {
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
      try { rows.push(await observe(mode, stream)) }
      finally { vi.useRealTimers() }
    }
  }
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
  try { rows.push(await observe("never", false, 6)) }
  finally { vi.useRealTimers() }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("bounds each invocation callback separately and leaves stream events to the reader", async () => {
  const expected = readFileSync(join(dirname(parity), "session_observer_lag.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
