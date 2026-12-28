import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"

it("keeps detached remote metadata in the timeline and replaces it on relink", async () => {
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })
  const managed = createManagedAgentTeam({ registry: new ModelRegistry(), lead: agent("lead"),
    workerTemplate: agent("worker"), progressUpdates: false })
  const { team } = managed
  function link(agentId: string) {
    const transport = { agentId, protocol: "a2a", async send() { return { kind: "task", text: "ok" } } }
    return team.linkAgent({ name: "visitor", transport, description: "far" } as never)
  }
  function read() {
    const roster = team.members().some(row => row.name === "visitor")
    const snapshot = team.snapshot().members.filter(row => row.name === "visitor")
    return [roster, ...snapshot.map(row => [row.agentId, row.attached, row.status])]
  }
  try {
    const unlink = link("previous")
    unlink()
    const detached = read()
    const second = link("current")
    unlink()
    const replacement = read()
    second()
    expect([detached, replacement, read()]).toMatchInlineSnapshot(`
      [
        [
          false,
          [
            "previous",
            false,
            "idle",
          ],
        ],
        [
          true,
          [
            "current",
            true,
            "idle",
          ],
        ],
        [
          false,
          [
            "current",
            false,
            "idle",
          ],
        ],
      ]
    `)
  } finally {
    await managed.dispose()
  }
})
