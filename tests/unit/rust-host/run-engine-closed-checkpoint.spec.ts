import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

function createSession() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  return defineAgent({
    id: "closed-checkpoint", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the fixture.", compaction: false,
  }).createSession({ registry })
}

it("keeps a closed session's snapshot and pending input available without a live run", async () => {
  const session = createSession()
  await session.run("Initial input.")
  session.inject("Pending input.")
  const snapshot = session.snapshot()
  const text = snapshot.history.entries.at(-1)?.event
  expect(text).toMatchObject({ kind: "user", message: { content: [{ type: "text", text: "Pending input." }] } })
  await session.close()
  expect(session.hasUnansweredInput()).toBe(true)
  expect(session.snapshot()).toEqual(snapshot)
  expect(session.history.entries()).toEqual(snapshot.history.entries)
  expect(session.memory.snapshot()).toEqual(snapshot.memory)
  await session.close()
})

it("keeps the identity of an already exposed history view when closing", async () => {
  const session = createSession()
  await session.run("Initial input.")
  const history = session.history
  const row = history.entries()[0]
  await session.close()
  expect(session.history).toBe(history)
  expect(history.entries()[0]).toBe(row)
})

it("delivers unread public events after the producer and session have closed", async () => {
  const session = createSession()
  const handle = session.stream("Check the record.")
  expect((await handle.result).text).toBe("Checked.")
  await session.close()
  const events = []
  for await (const event of handle) events.push(event)
  expect(events.at(-1)).toMatchObject({ type: "agent-end" })
  expect(events.filter(event => event.type === "agent-end")).toHaveLength(1)
  expect(events.filter(event => event.type === "text-delta")).toMatchObject([{ text: "Checked." }])
})
