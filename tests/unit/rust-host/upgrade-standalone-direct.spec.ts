import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import type { TurnOutcome } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

function replies(kind: string) {
  if (kind === "tool") return [batch(), answer("done")]
  if (kind === "marker") return [answer("<<deep-mode:answer-unchanged>>")]
  if (kind === "missing") return [answer().filter(chunk => chunk.type !== "usage")]
  return [answer()]
}

async function run(entry: typeof entries[number], kind: string) {
  const turn = direct(entry, replies(kind))
  const value = await turn.run(kind === "missing" ? { bounds: { maxTotalTokens: 50 } } : {}) as TurnOutcome | undefined
  if (!value) throw new Error("missing turn outcome")
  const { reason, text, toolCalls, steps, usage } = value
  const result = { reason, text, toolCalls, steps, usage: usage ?? {} }
  return { entry, kind, result, events: turn.events.map(e => e.type),
    requests: turn.model.requests.map(request => request.messages.map(m => m.role)),
    journal: turn.history.messages().map(m => m.role) }
}

async function exercise() {
  const rows = []
  for (const entry of entries) {
    for (const kind of ["simple", "marker", "tool", "missing"]) rows.push(await run(entry, kind))
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "direct.json"), "utf8"))
it("takes direct turns from history and commits requests and tool messages in event order", async () => {
  expect(await exercise()).toEqual(expected)
})
