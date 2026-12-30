import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { it, expect } from "vitest"
import { MessageId, createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"

function user(text: string) {
  return { kind: "user" as const, message: createUserMessage({
    source: { kind: "user" }, content: [{ type: "text", text }],
  }) }
}

function collect(history: History) {
  const visible = history.surface().map(({ seq, message }) => [seq, message.content])
  const entries = history.entries().map(({ seq, surfaceOp }) => [seq, surfaceOp])
  return { visible, entries, generation: history.generation() }
}

function rejected(action: () => void) {
  try { action() } catch (error) { return (error as Error).message }
  throw new Error("expected the journal to refuse this operation")
}

function exercise() {
  const limits = { maxEntries: 8, maxEntryBytes: 400 }
  const history = new History(limits)
  history.appendBatch(["one", "two", "three", "four"].map(text => ({ event: user(text) })))
  const before = collect(history)
  history.append(user("first and third"), { op: "replace", from: 1, to: 3, targets: [1, 3] })
  const selected = collect(history)
  const saved = history.snapshot()
  const restored = History.fromSnapshot(saved, limits)
  restored.append(user("remaining"), { op: "replace", from: 2, to: 4 })
  const replaced = collect(restored)
  const large = rejected(() => restored.appendBatch([{ event: user("small") }, { event: user("a".repeat(500)) }]))
  const hidden = rejected(() => restored.append(user("missing"), { op: "replace", from: 1, to: 1 }))
  const seq = restored.append(user("next")).seq
  const count = rejected(() => History.fromSnapshot(saved, { maxEntries: 4 }))
  return { before, selected, replaced, large, hidden, seq, count, final: collect(restored), original: collect(history) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "journal.json"), "utf8"))

it("preserves identities, projection and rejected transactions through restore", () => {
  expect(exercise()).toEqual(expected)
})
import { completedHistoryPrefix, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fixture } from "./upgrade-fixture"

async function prefixes() {
  const lookup = defineTool({ name: "lookup", description: "lookup", parameters: { type: "object" },
    execute: () => "found" })
  const def = { model: "gpt-6-luna", tools: [lookup], compaction: false, memory: false }
  const run = await fixture({ def, replies: [batch(call("one", "lookup"), call("two", "lookup")), answer("done")] })
  const { report } = await run.run()
  if (!("history" in run.session)) throw Error("expected a session")
  const { entries } = run.session.history.snapshot()
  const cuts = entries.map(({ event }, i) => [
    event.kind, completedHistoryPrefix({ version: 1, entries: entries.slice(0, i + 1) }).length,
  ])
  return { cuts, calls: report.modelCalls.length, attempts: report.modelCalls.flatMap(c => c.attempts).length,
    tokens: report.usage.reported.totalTokens, status: report.status, events: run.events.map(e => e.type) }
}

it("only carries history through the last fully settled tool group", async () => {
  const saved: unknown = JSON.parse(readFileSync(join(dirname(parity), "prefix.json"), "utf8"))
  expect(await prefixes()).toEqual(saved)
})

function rejections() {
  const history = new History()
  const known = user("original")
  const copy = { ...known, message: { ...known.message, id: MessageId("known") } }
  history.append(copy)
  history.append(user("next"))
  const duplicate = rejected(() => history.appendBatch([{ event: user("staged") }, { event: copy }]))
  const repeated = rejected(() => history.append(user("repeat"), { op: "replace", from: 1, to: 1, targets: [1, 1] }))
  const future = rejected(() => history.append(user("future"), { op: "replace", from: 1, to: 3 }))
  const seq = history.append(user("merged"), { op: "replace", from: 1, to: 2, targets: [2, 1] }).seq
  return { duplicate, repeated, future, seq, ...collect(history) }
}

it("keeps the original generation and next sequence after a rejected batch", () => {
  const cases: unknown = JSON.parse(readFileSync(join(dirname(parity), "journal-rejected.json"), "utf8"))
  expect(rejections()).toEqual(cases)
})
