import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, Script } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const prompt = (text: string) => createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text }] })

async function delivery() {
  const agent = defineAgent({ id: "desk", instructions: "Answer.", provider: "p", model: "gpt-6-luna" })
  const registry = new ModelRegistry()
  const model = new Script([answer("first"), answer("second")], true)
  registry.registerAdapter(["p"], model)
  const session = agent.createSession({ registry })
  try {
    const messages = [prompt("go"), prompt("more"), prompt("last")] as const
    const counts: number[] = []
    const waiting = [session.hasUnansweredInput()]
    model.beforeChunk = chunk => {
      if (counts.length || chunk.type !== "text-delta") return
      counts.push(session.inject(messages[1]), session.inject(messages[2]))
    }
    const first = await session.run(messages[0])
    await session.whenIdle()
    waiting.push(session.hasUnansweredInput())
    const previous = session.lastOutcome()
    const second = await session.runPending()
    waiting.push(session.hasUnansweredInput())
    const duplicate = () => {
      try { session.inject(messages[0]) }
      catch (error) {
        if (!(error instanceof Error)) throw error
        return error.message.replace(messages[0].id, "first-id")
      }
      throw Error("duplicate accepted")
    }
    const requests = model.requests.map(request => request.messages.flatMap(message => {
      const index = messages.findIndex(item => item.id === message.id)
      return index < 0 ? [] : [index]
    }))
    const last = session.lastOutcome()
    if (!last || !previous) throw Error("missing outcome")
    const error = duplicate()
    await session.reset()
    const observed = {
      previous: previous.text, text: last.text, mode: last.mode, reason: last.reason,
      steps: last.steps, calls: last.toolCalls, completed: last.completed,
      submission: last.completion !== undefined, yielded: last.yielded ?? null,
      trace: last.traceId === second.outcome.traceId, reset: session.lastOutcome() === undefined,
    }
    return { counts, waiting, requests, duplicate: error, text: [first.outcome.text, second.outcome.text], observed }
  } finally { await session.close() }
}

it("answers messages injected during the final response before the run settles", async () => {
  const actual = await delivery()
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "session_delivery.json"), "utf8"))
  expect(actual).toEqual(expected)
})
