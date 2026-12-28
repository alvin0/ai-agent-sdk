import { expect, it } from "vitest"
import { createAgentRuntime, ModelAdapter, ModelRegistry, defineTool,
  type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, defineAgent, type AgentSession } from "@alvin0/ai-agent-sdk-core/agent"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"

const REFUSED = "cannot close an agent session while a run is active"
const CLOSED = "agent session is closed"
const rest = (ms: number) => new Promise(resolve => setTimeout(resolve, ms))

class Script extends ModelAdapter {
  requests = 0
  constructor(private readonly tool = false, private readonly gate?: Promise<void>) { super() }

  override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
    const first = this.requests++ === 0
    await (this.gate ?? rest(5))
    if (request.signal?.aborted) throw request.signal.reason
    if (first && this.tool) {
      yield { type: "block-end", index: 0,
        block: { type: "tool-call", id: "c", name: "act", arguments: "{}" } } as unknown as StreamChunk
      yield { type: "finish", reason: { kind: "tool-calls" } }
      return
    }
    yield { type: "block-end", index: 0, block: { type: "text", text: "answer" } }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

function open(execute?: (session: AgentSession) => unknown, gate?: Promise<void>) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["fixture"], new Script(execute !== undefined, gate))
  const ends: unknown[] = []
  const act = defineTool({ name: "act", description: "Act.", parameters: { type: "object" },
    execute: async () => { await execute?.(session); return "done" } })
  const session: AgentSession = defineAgent({ id: "closing", provider: "fixture", model: "test",
    instructions: "Answer.", tools: [act] })
    .createSession({ registry, lifecycleHooks: { SessionEnd: [{ handler: input => { ends.push(input.reason) } }] } })
  return { session, ends }
}

it("refuses to close while a run is active and lets the run finish", async () => {
  let finish!: () => void
  const gate = new Promise<void>(resolve => { finish = resolve })
  const { session, ends } = open(undefined, gate)
  const running = session.run("hi")
  try {
    await expect(session.close()).rejects.toThrow(REFUSED)
    await expect(session.close()).rejects.toThrow(REFUSED)
  } finally { finish() }
  expect((await running).text).toBe("answer")
  expect((await session.run("again")).text).toBe("answer")
  expect(ends).toEqual([])
  await session.close()
  expect(ends).toEqual(["close"])
  await expect(session.run("late")).rejects.toThrow(CLOSED)
  await session.close()
  expect(ends).toEqual(["close"])
})

it("refuses to close a stream, from a tool and from an event listener", async () => {
  const { session } = open()
  const handle = session.stream("hi")
  await expect(session.close()).rejects.toThrow(REFUSED)
  for await (const event of handle) if (event.type === "step-start") {
    await expect(session.close()).rejects.toThrow(REFUSED)
  }
  expect((await handle.result).text).toBe("answer")
  await session.close()

  const refusals: unknown[] = []
  const refuse = (at: AgentSession) => at.close().catch((error: Error) => { refusals.push(error.message) })
  const inside = open(refuse)
  const { text } = await inside.session.run("hi", { onEvent: event =>
    event.type === "agent-end" ? refuse(inside.session) : undefined })
  expect(text).toBe("answer")
  expect(refusals).toEqual([REFUSED, REFUSED])
  await inside.session.close()
})

it("closes directly after the result, the last event and an idle wait", async () => {
  for (const settle of [
    (session: AgentSession) => session.run("hi"),
    async (session: AgentSession) => { for await (const _ of session.stream("hi")) void _ },
    (session: AgentSession) => { void session.run("hi"); return session.whenIdle() },
    (session: AgentSession) => session.run("hi", { onEvent() {} }),
  ]) {
    const { session, ends } = open()
    await settle(session)
    await session.close()
    expect(ends).toEqual(["close"])
  }
})

it("ends the lead of a disposed team after its cancelled run", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["fixture"], new Script())
  const order: string[] = []
  const lead = defineAgent({ id: "lead", provider: "fixture", model: "test", instructions: "Lead." })
  const team = createManagedAgentTeam({ registry, lead, leadSessionOptions: { lifecycleHooks: {
    SessionEnd: [{ handler: async input => { await rest(5); order.push("end " + input.reason) } }],
  } } })
  const running = team.run("hi").catch((error: Error) => { order.push(error.message) })
  await rest(1)
  await team.dispose()
  order.push("disposed")
  await running
  expect(order.toSorted()).toEqual(["disposed", "end close", "managed agent team disposed"])
  expect(order.indexOf("end close")).toBeLessThan(order.indexOf("disposed"))
  await team.lead.close()
  expect(order).toHaveLength(3)
})

it("does not report a pending team message as an unhandled rejection when the runtime closes", async () => {
  const unhandled: unknown[] = []
  const listen = (error: unknown) => { unhandled.push(error) }
  process.on("unhandledRejection", listen)
  try {
    const runtime = await createAgentRuntime({ closeTimeoutMs: 20, providers: [defineModelProviderPlugin({
      id: "fixture", family: "fixture", displayName: "Fixture", routes: ["fixture"],
      setup(registrar) { registrar.registerAdapter(new Script()) },
    })] })
    const agent = runtime.agent({ id: "lead", instructions: "Lead.", model: { provider: "fixture", id: "test" } })
    const team = runtime.team({ id: "pending", members: [{ name: "lead", agent }] })
    team.linkAgent({ name: "remote", transport: { protocol: "test", agentId: "remote",
      send: () => new Promise(() => {}) } })
    const message = { from: "lead", target: "remote", message: "wait" }
    const sending = [team.sendMessage({ ...message, delivery: "wakeup" }), team.sendMessage(message)]
    await rest(5)
    await runtime.close()
    await rest(5)
    for (const sent of sending) await expect(sent).rejects.toBeDefined()
  } finally {
    process.off("unhandledRejection", listen)
  }
  expect(unhandled).toEqual([])
})
