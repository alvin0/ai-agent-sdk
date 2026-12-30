import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { it, expect } from "vitest"
import { ModelRegistry, defineAgent } from "@alvin0/ai-agent-sdk-core"
import type { HistoryLimits } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, Script } from "./upgrade-fixture"

const windows: HistoryLimits[] = [
  { maxEntries: 0 }, { maxEntryBytes: 0 }, { maxBytes: 0 }, { maxBytes: 1 },
  { maxEntries: 1 }, { maxEntries: 2 }, { maxEntryBytes: 32 }, { maxEntryBytes: 600, maxBytes: 600 },
  { maxEntries: 4 },
  { maxEntryBytes: 350, maxBytes: 350 }, { maxEntryBytes: 230 },
]

function failure(error: unknown) {
  if (!(error instanceof Error)) throw error
  return error.message
}

function open(historyLimits: HistoryLimits, script: Script) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], script)
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "x",
    compaction: false })
  return agent.createSession({ registry, historyLimits })
}

async function observe(historyLimits: HistoryLimits) {
  const script = new Script([answer("ok"), answer("two")])
  const session = open(historyLimits, script)
  const events: string[] = []
  const opts = { onEvent(e: { type: string }) { events.push(e.type) } }
  const replies: unknown[] = []
  try {
    for (const text of ["hi", "more"]) {
      try {
        const result = await session.run(text, opts)
        const { modelCalls, usage, status } = result.report
        replies.push({ status, text: result.text, calls: modelCalls.length,
          attempts: modelCalls.flatMap(c => c.attempts).length, tokens: usage.reported.totalTokens })
      } catch (error) {
        replies.push({ error: failure(error) })
        break
      }
    }
    const { history } = session
    const surface = history.surface().map(({ seq, message }) => [seq, message.role])
    const entries = history.entries().map(e => [e.seq, e.event.kind])
    return { replies, requests: script.requests.length, surface, entries, generation: history.generation(), events }
  } finally { await session.close() }
}

async function capture(historyLimits: HistoryLimits) {
  try { return { historyLimits, ...await observe(historyLimits) } }
  catch (error) { return { historyLimits, rejected: failure(error) } }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "history.json"), "utf8"))

it("keeps the committed projection and error order when a history limit is reached", async () => {
  const actual = []
  for (const limits of windows) actual.push(await capture(limits))
  expect(actual).toEqual(expected)
})
