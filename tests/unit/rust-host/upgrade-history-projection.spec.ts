import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { History, projectHistorySurface, projectMessages, type HistoryEntry } from "@alvin0/ai-agent-sdk-core/agent"

function project(entries: readonly HistoryEntry[]) {
  const surface = projectHistorySurface(entries)
  return { seq: surface.map(row => row.seq), messages: projectMessages(entries).map(m => m.content) }
}

function exercise() {
  const history = new History()
  const user = (text: string) => ({ kind: "user" as const, message: createUserMessage({
    source: { kind: "user" }, content: [{ type: "text", text }],
  }) })
  for (const text of ["a", "b", "c", "d"]) history.append(user(text))
  history.append(user("joined"), { op: "replace", from: 1, to: 3, targets: [1, 3] })
  history.append(user("merged"), { op: "replace", from: 2, to: 4 })
  const entries = history.entries()
  return [project(entries.slice(0, 4)), project(entries.slice(2, 5)), project(entries), project([])]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "projection.json"), "utf8"))

it("projects an independent prefix and sparse ranges with the original sequence numbers", () => {
  expect(exercise()).toEqual(expected)
})
