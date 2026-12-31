// Reference 0.1.19. Public guidance, default roles, ancestry and the lead's available tools.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  buildDelegationStrategy, DELEGATION_STRATEGY, DEFAULT_SPAWN_SETUP_TIMEOUT_MS,
  managedAgentRolePresets, MANAGED_DELEGATION_RUNTIME,
} from "../../../packages/core/src/agent/team/index.ts"
import { openScript } from "./team-script-fixture.ts"

async function surface(depth: number) {
  const { team, requests } = openScript({ lead: [{ text: "done" }] }, {
    team: { id: "child", parentTeamId: "parent", depth: 2 },
    leadDescription: "coordinator", depth, maxDepth: 1, allowModelWorkerCancellation: false,
    autoLeadCoordination: false, modelToolSurface: "lean",
  })
  try {
    await team.run("probe")
    const snapshot = team.team.snapshot()
    const tools = requests[0]?.tools?.map(tool => tool.name) ?? []
    return { parent: snapshot.parentTeamId, depth: snapshot.depth,
      tools: tools.filter(name => /^(spawn_agent|spawn_agents|close_agent|wait_agents)$/.test(name)) }
  } finally { await team.dispose(); await team.team.dispose() }
}

async function sample() {
  const roles = managedAgentRolePresets({ readOnlyTools: ["inspect", "search"] })
  expect(Object.isFrozen(roles)).toBe(true)
  expect(roles.every(role => Object.isFrozen(role))).toBe(true)
  expect(roles[0]?.tools).toBe(roles[2]?.tools)
  expect(Object.isFrozen(roles[0]?.tools)).toBe(true)
  return { defaultMs: DEFAULT_SPAWN_SETUP_TIMEOUT_MS, roles, defaults: managedAgentRolePresets(),
    explicit: buildDelegationStrategy("explicit"), proactive: buildDelegationStrategy(),
    guidance: DELEGATION_STRATEGY, runtime: MANAGED_DELEGATION_RUNTIME,
    root: await surface(0), child: await surface(1) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("offers bounded delegation, fresh reviewers and an independently attributed nested team", async () => {
  expect(await sample()).toEqual(JSON.parse(readFileSync(join(dirname(parity), "team_strategy.json"), "utf8")))
})
