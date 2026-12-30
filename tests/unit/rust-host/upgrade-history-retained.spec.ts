import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createMessage } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"

function original() {
  const history = new History()
  const content = ["YQ==", "Yg=="].map(data => ({ type: "image" as const,
    source: { kind: "base64" as const, mediaType: "image/png" as const, data } }))
  history.append({ kind: "assistant", message: createMessage({ role: "assistant", content,
    source: { kind: "model", provider: "p", model: "gpt-6-luna" } }) })
  return history
}

function view(history: History) {
  const policy = history.imageRetentionPolicy()
  return {
    policy: policy ? [policy.keepLatest, policy.persist] : null,
    stats: history.imageRetentionSnapshot() ?? null,
    messages: history.messages().map(m => m.content),
  }
}

function restored() {
  const history = new History()
  const source = { kind: "base64" as const, mediaType: "image/png" as const, data: "YWFh".repeat(1000) }
  const content = [{ type: "image" as const, source }]
  history.append({ kind: "assistant", message: createMessage({ role: "assistant", content,
    source: { kind: "model", provider: "p", model: "gpt-6-luna" } }) })
  const snapshot = history.snapshot()
  const limits = { maxEntryBytes: 1024, maxBytes: 1024 }
  const policy = { keepLatest: 0, persist: "drop-pruned" as const }
  const projected = view(History.fromSnapshot(snapshot, limits, policy))
  try {
    History.fromSnapshot(snapshot, limits, { keepLatest: 0 })
    return { projected }
  } catch (error) {
    return { projected, error: (error as Error).message }
  }
}

function exercise() {
  const source = original()
  source.recordImageRetention({ imagesPruned: 10, bytesSaved: 100 })
  const before = view(source)
  const snapshot = source.snapshot()
  const working = History.fromSnapshot(snapshot, {}, { keepLatest: 1, persist: "drop-pruned" })
  working.recordImageRetention({ imagesPruned: 2, bytesSaved: 20 })
  const after = view(working)
  working.configureImageRetention({ keepLatest: 0, persist: "drop-pruned" })
  return { before, after, again: view(working), source: view(source), ...restored() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "retained.json"), "utf8"))

it("restores saved images under the destination budget and keeps request counts separate", () => {
  expect(exercise()).toEqual(expected)
})
