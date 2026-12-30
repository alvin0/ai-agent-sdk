import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createMessage, ToolCallId, type Message } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { createContextOptimizer } from "@alvin0/ai-agent-sdk-core/memory"
import { createMemorySpillStore } from "@alvin0/ai-agent-sdk-core/tools"

const text = "build \ue000\ue000📜\n".repeat(300) + "FAIL file.ts:2\nexit 1"
function journal() {
  const history = new History()
  for (const name of ["dump", "read_tool_output"]) {
    const callId = ToolCallId(name)
    const content = [{ type: "text" as const, text }]
    const message = createMessage({ role: "user", source: { kind: "tool", name, callId },
      content: [{ type: "tool-result", toolCallId: callId, content }] })
    history.append({ kind: "tool-call", name, callId, rawArguments: "{}" })
    history.append({ kind: "tool-result", callId, message, result: { content, value: text, isError: false } })
  }
  return history
}

function rows(messages: readonly Message[]) {
  return messages.flatMap(m => m.content.flatMap(block => {
    if (block.type !== "tool-result") return []
    return block.content.flatMap(child => child.type === "text" ? [child.text === text ? "raw" : child.text] : [])
  }))
}

async function exercise() {
  const history = journal()
  const store = createMemorySpillStore({ maxEntries: 1 })
  const optimizer = createContextOptimizer({
    store, observationThresholdBytes: 600, summaryBytes: 300, fullRequests: 1,
  })
  const snapshot = history.snapshot()
  const messages = history.messages()
  const signal = new AbortController().signal
  async function project() {
    const result = await optimizer.hooks.beforeStep!({ snapshot, messages, turn: 0, step: 1,
      signal, emit: async () => {} })
    if (result.kind !== "proceed") throw Error(result.reason)
    return rows(result.messages ?? messages)
  }
  function mark(selected: readonly Message[]) {
    return optimizer.hooks.checkpoint!({ kind: "before-model-request", snapshot, signal,
      request: { provider: "p", model: "gpt-6-luna", messages: selected } })
  }
  const answers = [await project()]
  await mark(messages.slice(1))
  answers.push(await project())
  await mark(messages)
  answers.push(await project(), await project())
  await store.save("different", { toolName: "tick", callId: "tick" })
  answers.push(await project())
  optimizer.dispose()
  return { answers, metrics: optimizer.metrics(), raw: rows(history.messages()) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "packing.json"), "utf8"))

it("counts final request exposures and stops showing an evicted locator", async () => {
  expect(await exercise()).toEqual(expected)
})
