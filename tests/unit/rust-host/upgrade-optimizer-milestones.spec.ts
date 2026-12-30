import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage, type Message } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { createContextOptimizer } from "@alvin0/ai-agent-sdk-core/memory"
import { createMemorySpillStore } from "@alvin0/ai-agent-sdk-core/tools"

function makeHistory() {
  const history = new History()
  for (const text of ["goal", "data".repeat(250), "task".repeat(250), "keep"]) {
    const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text }] })
    history.append({ kind: "user", message })
  }
  return history
}

function project(messages: readonly Message[]) {
  return messages.map(message => message.content.map(block =>
    block.type === "text" ? block.text.slice(0, 40) : block.type))
}

function rejected(work: () => void) {
  try { work() } catch (error) {
    if (error instanceof Error) return error.message
    throw error
  }
  throw Error("expected refusal")
}

type Optimizer = ReturnType<typeof createContextOptimizer>
async function prepare(owner: Optimizer, history: History, messages = history.messages()) {
  const signal = new AbortController().signal
  const result = await owner.hooks.beforeStep!({ signal, messages, snapshot: history.snapshot(),
    turn: 0, step: 1, emit: async () => {} })
  return result.kind === "reject" ? result.reason : project(result.messages ?? messages)
}

function complete(owner: Optimizer) {
  function add(id: string, throughSeq: number, compactionCost = 0) {
    owner.completeMilestone({ id, throughSeq, summary: "resolved", remainingTurns: 3, compactionCost })
  }
  add("future", 6)
  add("expensive", 2, 9000)
  add("lost", 2)
  add("first", 2)
  add("overlap", 2)
  add("second", 3)
  return [rejected(() => add("lost", 3)), rejected(() => add("", 2)),
    rejected(() => add("bad cost", 1, -1)), rejected(() => add("zero", 0))]
}

async function exercise() {
  const history = makeHistory()
  const archives: unknown[] = []
  const owner = createContextOptimizer({ store: createMemorySpillStore(), maxMilestones: 7,
    async archive(snapshot, milestone, signal) {
      archives.push([milestone.id, snapshot.entries.length, signal.aborted])
      if (milestone.id === "lost") throw Error("storage full")
    } })
  const errors = complete(owner)
  const first = await prepare(owner, history)
  const repeated = await prepare(owner, history)
  const redacted = history.messages().map((message, index) => index !== 1 ? message : {
    ...message, content: [{ type: "text" as const, text: "redacted" }],
  })
  const changed = await prepare(owner, history, redacted)
  const again = await prepare(owner, history)
  const other = await prepare(owner, makeHistory())
  owner.completeMilestone({ id: "last", throughSeq: 4, summary: "ok", remainingTurns: 1, compactionCost: 0 })
  errors.push(rejected(() => complete(owner)))
  owner.dispose()
  errors.push(rejected(() => complete(owner)))
  const disposed = await prepare(owner, history)
  return { archives, first, repeated, changed, again, other, errors, disposed, metrics: owner.metrics() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "milestones.json"), "utf8"))

it("archives raw history before projecting a milestone and invalidates stale summaries", async () => {
  expect(await exercise()).toEqual(expected)
})
