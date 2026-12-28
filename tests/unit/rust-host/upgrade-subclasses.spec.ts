import { expect, it } from "vitest"
import { AgentMemory, History, createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { fixture, Script } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"

class Journal extends History {
  #label = "review"
  label() { return this.#label }
  override snapshot() { return super.snapshot() }
}
class Memory extends AgentMemory {
  #label = "local"
  label() { return this.#label }
}

it("shares inherited history and memory with the application", async () => {
  const rows = []
  for (const stream of [false, true]) {
    const history = new Journal()
    const memory = stream ? new Memory() : new (class extends AgentMemory {})()
    const f = await fixture({ session: { history, memory } })
    if (stream) {
      for await (const event of f.session.stream("hello")) {
        if (event.type === "turn-end") rows.push(event.outcome.text)
      }
    } else rows.push((await f.run()).text)
    rows.push(history.label(), history.entries().length, memory.items().length)
  }
  for (const entry of entries) {
    const history = new Journal()
    const f = direct(entry)
    history.append(f.history.entries()[0]!.event)
    await f.run({ history })
    rows.push(history.label(), history.messages().map(m => m.role))
  }
  const memory = new Memory()
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })
  const team = createManagedAgentTeam({ registry, lead: agent("lead"), workerTemplate: agent("worker"),
    leadSessionOptions: { memory }, workerSessionOptions: { memory: new Memory() } })
  try {
    await team.spawn({ name: "a", task: "go" })
    await team.whenQuiet()
    rows.push((await team.run("hello")).text, memory.label(), memory.items().length)
  } finally { await team.dispose() }
  expect(rows).toMatchInlineSnapshot(`
    [
      "ok",
      "review",
      2,
      1,
      "ok",
      "review",
      2,
      1,
      "review",
      [
        "user",
        "assistant",
      ],
      "review",
      [
        "user",
        "assistant",
      ],
      "ok",
      "local",
      1,
    ]
  `)
})
