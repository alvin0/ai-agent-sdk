import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"

it("shares a writable member event between observers without exposing roster updates", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const agent = (id: string) => defineAgent({ id, instructions: "x", model: "gpt-6-luna", provider: "p" })
  const log: unknown[] = []
  const managed = createManagedAgentTeam({ lead: agent("lead"), workerTemplate: agent("worker"), registry,
    progressUpdates: false, team: { id: "test", onEvent(e) {
      if (e.type === "member-attached" && e.member.name === "worker") {
        log.push([Reflect.set(e, "tag", "seen"), Reflect.set(e.member, "description", "changed")])
      }
    } } })
  const off = managed.team.subscribe(e => {
    if (e.type === "member-attached") log.push(Reflect.get(e, "tag"))
  })
  try {
    await managed.spawn({ name: "worker", task: "work" })
    await managed.whenQuiet()
    log.push(managed.team.members().some(m => m.description === "changed"))
    expect(log).toMatchInlineSnapshot(`
      [
        [
          true,
          false,
        ],
        "seen",
        false,
      ]
    `)
  } finally {
    off()
    await managed.dispose()
  }
})
