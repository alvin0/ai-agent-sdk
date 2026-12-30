import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createMessage, ToolCallId } from "@alvin0/ai-agent-sdk-core"
import { History, type HistoryEvent } from "@alvin0/ai-agent-sdk-core/agent"

const callId = ToolCallId("ask")
const invoke = { kind: "tool-call", callId, name: "lookup", rawArguments: "{}" } as const

function reply() {
  const content = [{ type: "text" as const, text: "found" }]
  const message = createMessage({ role: "user", source: { kind: "tool", name: "lookup", callId },
    content: [{ type: "tool-result", toolCallId: callId, content }] })
  return { kind: "tool-result", callId, message, result: { isError: false, value: "found", content } } as const
}

function attempt(history: History, events: readonly HistoryEvent[]) {
  try {
    history.appendBatch(events.map(event => ({ event })))
    return history.entries().length
  } catch (error) {
    return (error as Error).message
  }
}

function exercise() {
  const history = new History()
  const first = attempt(history, [invoke, reply(), reply()])
  const restored = History.fromSnapshot(history.snapshot())
  const second = attempt(restored, [reply()])
  const invalid = { ...invoke, name: " " }
  const duplicate = attempt(restored, [invalid])
  const batch = attempt(new History(), [invoke, invalid])
  const msg = reply()
  const rejected = attempt(new History(), [msg, msg])
  return { first, second, duplicate, batch, reused: typeof rejected === "string" }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "claims.json"), "utf8"))

it("distinguishes call IDs and reply message IDs, reporting the first conflict in admission order", () => {
  expect(exercise()).toEqual(expected)
})
