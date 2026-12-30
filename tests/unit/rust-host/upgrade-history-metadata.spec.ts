import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createMessage, createUserMessage, ToolCallId } from "@alvin0/ai-agent-sdk-core"
import { History, type HistoryEvent } from "@alvin0/ai-agent-sdk-core/agent"

const at = "2024-02-29T00:00:00.000Z"
const compactionId = "k"
const start = { kind: "compaction-start", compactionId, trigger: "pressure", at } as const
const summary = { kind: "compaction-summary", compactionId, summary: "saved", shadowedSeqs: [1],
  estimatedTokensBefore: 800, estimatedTokensAfter: 300, provider: "p", model: "gpt-6-luna",
  usage: { inputTokens: 0, outputTokens: 2, cacheReadTokens: 6, totalTokens: 9 } } as const
const end = { kind: "compaction-end", compactionId, at, status: "completed", thresholdTokens: 700,
  estimatedNonCompactableTokens: 30, backoffReason: "low-savings", cooldownSteps: 4 } as const
const prune = { kind: "compaction-prune", callId: ToolCallId("call"),
  originalSeq: 1, charsBefore: 500, charsAfter: 10 } as const

function initial() {
  const history = new History()
  const content = [{ type: "text" as const, text: "remember" }]
  history.append({ kind: "user", message: createUserMessage({ source: { kind: "user" }, content }) })
  history.append({ kind: "assistant", message: createMessage({ role: "assistant", content,
    source: { kind: "model", provider: "p", model: "gpt-6-luna" } }),
    interrupted: true, omittedImages: 2, usage: { inputTokens: 5, outputTokens: 0 } })
  return history
}

function refused(events: readonly HistoryEvent[]) {
  const history = initial()
  try {
    history.appendBatch(events.map(event => ({ event })))
    return null
  } catch (error) {
    return [(error as Error).message, history.entries().length, history.generation()]
  }
}

function exercise() {
  const history = initial()
  const failed = { kind: "compaction-end", compactionId: "f", at, status: "failed", error: "failed" } as const
  const events = [start, prune, summary, end, { ...start, compactionId: "f" }, failed]
  history.appendBatch(events.map(event => ({ event })))
  const restored = History.fromSnapshot(history.snapshot())
  const entries = restored.entries().slice(1).map(({ event }) => {
    if (event.kind !== "assistant") return event
    const { message: _message, ...fields } = event
    return fields
  })
  const errors = [
    refused([summary]), refused([start, start]), refused([end]), refused([start, end]),
    refused([start, summary, summary]), refused([start, summary, end, end]), refused([start, summary, end, summary]),
    refused([start, { ...summary, estimatedTokensAfter: 801 }]),
    refused([{ ...start, at: "2024-02-31T00:00:00.000Z" }]),
    refused([start, { ...summary, shadowedSeqs: [3] }]), refused([start, { ...summary, shadowedSeqs: [1, 1] }]),
    refused([start, summary, { ...end, cooldownSteps: 0 }]), refused([{ ...prune, originalSeq: 3 }]),
    refused([{ ...prune, charsAfter: 501 }]), refused([start, { ...failed, compactionId, thresholdTokens: 20 }]),
    refused([{ kind: "tool-call", name: " ", callId: ToolCallId("c"), rawArguments: "{}" }]),
  ]
  const dates = [
    "2024-01-01", "-000001-01-01T00:00:00.000Z", "+010000-01-01T00:00:00.000Z",
    "+275760-09-13T00:00:00.000Z", "+275760-09-13T00:00:00.001Z", " ",
  ].map(at => refused([{ ...start, at }]))
  return { entries, errors, dates }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "metadata.json"), "utf8"))

it("checks compaction lifecycles and metadata before admitting an application batch", () => {
  expect(exercise()).toEqual(expected)
})
