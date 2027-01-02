import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { it, expect } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { createContextOptimizer } from "@alvin0/ai-agent-sdk-core/memory"
import { createMemorySpillStore } from "@alvin0/ai-agent-sdk-core/tools"

function history() {
  const result = new History()
  for (const text of ["pin", "record".repeat(500), "last"]) {
    const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text }] })
    result.append({ kind: "user", message })
  }
  return result
}

async function restored() {
  let archives = 0
  const owner = createContextOptimizer({
    store: createMemorySpillStore(), async archive() { archives++ },
  })
  owner.completeMilestone({ throughSeq: 2, id: "one", summary: "done", remainingTurns: 3, compactionCost: 0 })
  const initial = history()
  const restored = History.fromSnapshot(structuredClone(initial.snapshot()))
  const projections = []
  for (const source of [initial, restored, history(), new History(), restored]) {
    const messages = source.messages()
    const result = await owner.hooks.beforeStep!({ signal: new AbortController().signal,
      messages, snapshot: source.snapshot(), turn: 0, step: 1, emit: async () => {} })
    projections.push(result.kind === "reject" ? result.reason : (result.messages ?? messages).length)
  }
  const metrics = owner.metrics()
  owner.dispose()
  return { archives, projections, metrics }
}

it("restores an optimizer scope from the original history and retains it through refused scopes", async () => {
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "optimizer_restore.json"), "utf8"))
  expect(await restored()).toEqual(expected)
})
