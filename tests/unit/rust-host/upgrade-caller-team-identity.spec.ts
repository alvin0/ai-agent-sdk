import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"

it("keeps the supplied team ancestry independent of delegation limits", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const agent = (id: string) => defineAgent({ id, provider: "p", model: "gpt-6-luna", instructions: "x" })
  const managed = createManagedAgentTeam({
    registry, lead: agent("l"), workerTemplate: agent("w"), progressUpdates: false,
    team: { id: "branch", parentTeamId: "root", depth: 4 }, depth: 1, maxDepth: 2, leadDescription: "Parent",
  })
  const events = new Set<string>()
  managed.team.subscribe(event => {
    if (event.type === "team-timeline") events.add([event.teamId, event.parentTeamId, event.depth].join("/"))
  })
  try {
    await managed.spawn({ name: "one", task: "go" })
    await managed.whenQuiet()
    const { teamId, parentTeamId, depth } = managed.team.snapshot()
    const lead = managed.team.members().find(member => member.role === "lead")
    expect({ teamId, parentTeamId, depth, description: lead?.description, events }).toMatchInlineSnapshot(`
      {
        "depth": 4,
        "description": "Parent",
        "events": Set {
          "branch/root/4",
        },
        "parentTeamId": "root",
        "teamId": "branch",
      }
    `)
  } finally { await managed.dispose() }
})
