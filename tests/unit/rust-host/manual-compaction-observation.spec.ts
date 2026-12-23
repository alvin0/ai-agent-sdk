import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, type StreamChunk } from "../../../packages/core/src/index.ts"
import { defineAgent } from "../../../packages/core/src/agent/index.ts"
import { compactOwnedRuntimeSession, states } from "../../../packages/core/src/internal/rust-host/run-engine-session.ts"

function registry() {
  const models = new ModelRegistry()
  models.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Ready." }
      yield { type: "block-end", index: 0, block: { type: "text", text: "Ready." } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  return models
}

it.each([false, true])("samples the manual boundary before admission and mode at publication (explicit %s)", async explicit => {
  let log: string[] = []
  let opened = false
  let admitted = false
  const observation = {
    get mode() {
      log.push("mode")
      if (!opened) return "operational"
      return admitted ? "reliable" : "audit"
    },
  }
  if (explicit) Object.defineProperty(observation, "requiredBoundary", {
    get() {
      log.push("boundary")
      return admitted || !opened ? "none" : "local-durable"
    },
  })
  const session = defineAgent({ id: "manual-boundary", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer briefly." })
    .createSession({ registry: registry(), observation: observation as never })
  try {
    // The first run opens the session engine.
    await session.run("hello")
    const { engine } = states.get(session)!
    let terminal: unknown
    vi.spyOn(engine, "canCompact").mockReturnValue(false)
    vi.spyOn(engine, "commitCompaction").mockImplementation(input => {
      const { value } = JSON.parse(input) as { value: { terminal?: { observation: unknown } } }
      if (value.terminal) {
        log.push("terminal")
        terminal = value.terminal.observation
        return JSON.stringify({ op: "finish", value: { report: {} } })
      }
      log.push("admit")
      admitted = true
      return JSON.stringify({ op: "finish", value: false })
    })
    log = []
    opened = true
    await compactOwnedRuntimeSession(session, {})
    expect(log).toEqual([explicit ? "boundary" : "mode", "admit", "mode", "terminal"])
    expect(terminal).toEqual(explicit
      ? { requiredBoundary: "local-durable", mode: "reliable" }
      : { defaultMode: "audit", mode: "reliable" })
  } finally {
    vi.restoreAllMocks()
    await session.close()
  }
})
