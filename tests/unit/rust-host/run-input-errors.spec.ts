import { expect, it } from "vitest"
import { AgentRunError, createManagedAgentTeam, defineAgent } from "../../../packages/core/src/agent/index.ts"
import { createMessage, ModelAdapter, ModelRegistry, type StreamChunk } from "../../../packages/core/src/index.ts"

const agent = defineAgent({
  id: "inputs", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
})

function offline() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Done" }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  return registry
}

const message = createMessage({
  role: "user", source: { kind: "app", producer: "test" }, content: [{ type: "text", text: "Go." }],
})
const { id: _, ...unnamed } = message
const role = "agent input message must have role user"
const inputs: [string, unknown, unknown][] = [
  ["a number", 5, role],
  ["null", null, expect.any(String)],
  ["an empty object", {}, role],
  ["an assistant message", { ...message, role: "assistant" }, role],
  ["a message without an id", unnamed, expect.stringContaining("id must be a non-empty string")],
]

it.each(inputs)("ends a run that starts with %s as a failed run", async (_name, input, text) => {
  const session = agent.createSession({ registry: offline() })
  const events: string[] = []
  const error = await session.run(input as never, { onEvent: event => { events.push(event.type) } })
    .catch((reason: unknown) => reason)
  expect(error).toBeInstanceOf(AgentRunError)
  expect(error).toMatchObject({
    code: "AGENT_RUN_FAILED", message: text, cause: expect.any(TypeError),
    report: { status: "error", modelCalls: [], operationCounts: { hook: { total: 0 }, memory: { total: 0 } } },
  })
  expect(events).toEqual([])
  expect(session.history.messages()).toEqual([])
  expect(await session.run("Go.")).toMatchObject({ text: "Done" })
  await session.close()
})

it.each(inputs)("gives the reader of a stream or a team the same error for %s", async (_name, input, text) => {
  const session = agent.createSession({ registry: offline() })
  const read = async () => {
    for await (const event of session.stream(input as never)) expect(event).toBeUndefined()
  }
  await expect(read()).rejects.toMatchObject({ code: "AGENT_RUN_FAILED", message: text })
  await session.close()
  const team = createManagedAgentTeam({ registry: offline(), lead: agent, collaboration: false })
  await expect(team.run(input as never)).rejects.toMatchObject({ code: "AGENT_RUN_FAILED", message: text })
  expect(await team.run("Go.")).toMatchObject({ text: "Done" })
  await team.dispose()
})
