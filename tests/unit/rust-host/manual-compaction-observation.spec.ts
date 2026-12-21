import { expect, it } from "vitest"
import { performRuntimeCompaction, type CompactionPort } from "../../../packages/core/src/internal/rust-host/run-engine-compaction.ts"

it.each([false, true])("samples the manual boundary before admission and mode at publication (explicit %s)", async explicit => {
  const log: string[] = []
  let admitted = false
  const observation = {
    get mode() {
      log.push("mode")
      return admitted ? "reliable" : "audit"
    },
  }
  if (explicit) Object.defineProperty(observation, "requiredBoundary", {
    get() {
      log.push("boundary")
      return admitted ? "none" : "local-durable"
    },
  })
  const owner = { options: { observation } } as unknown as Parameters<typeof performRuntimeCompaction>[0]
  let terminal: unknown
  const engine: CompactionPort = {
    canCompact: () => false,
    selectCompaction() { throw new Error("unexpected selection") },
    commitCompaction(input) {
      const { value } = JSON.parse(input) as { value: { terminal?: { observation: unknown } } }
      if (value.terminal) {
        log.push("terminal")
        terminal = value.terminal.observation
        return JSON.stringify({ op: "finish", value: { report: {} } })
      }
      log.push("admit")
      admitted = true
      return JSON.stringify({ op: "finish", value: false })
    },
  }
  let reads = 0
  const policy = { get teardownTimeoutMs() { reads++; return 50 } } as Parameters<typeof performRuntimeCompaction>[3]
  await performRuntimeCompaction(owner, engine, {}, policy, [], { signal: new AbortController().signal })
  expect(reads).toBe(1)
  expect(log).toEqual([explicit ? "boundary" : "mode", "admit", "mode", "terminal"])
  expect(terminal).toEqual(explicit
    ? { requiredBoundary: "local-durable", mode: "reliable" }
    : { defaultMode: "audit", mode: "reliable" })
})
