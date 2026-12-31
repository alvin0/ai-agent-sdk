// Reference 0.1.19. Long-lived peer sessions, with and without an explicit lead.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import {
  AgentTeam, createDefinedAgentTeam, MANAGED_TEAM_FEATURES,
} from "@alvin0/ai-agent-sdk-core/agent"
import { answer, Script, tool } from "./upgrade-fixture"

function source(text: string) {
  const registry = new ModelRegistry()
  const model = new Script([answer(text + "-one"), answer(text + "-two")])
  registry.registerAdapter(["offline"], model)
  return { registry, model }
}

function agent(id: string) {
  return defineAgent({ id, instructions: "Private " + id, tools: [tool(() => 1, "own_" + id)],
    provider: "offline", model: "gpt-6-luna", mode: "basic", compaction: false })
}

function requests(model: Script) {
  return model.requests.map(r => ({
    messages: r.messages.length, tools: r.tools?.map(t => t.name) ?? [],
    private: String(r.system).includes("Private author"),
    extra: String(r.system).includes("Explain what changed"),
  }))
}

function roster(team: AgentTeam) {
  return team.snapshot().members.map(row => ({
    name: row.name, role: row.role, id: row.agentId, conversation: row.conversationId,
    attached: row.attached, status: row.status, calls: row.modelCalls, runs: row.runs,
  }))
}

function failure(run: () => unknown) {
  try {
    run()
    return "accepted"
  } catch (error) {
    return (error as Error).message
  }
}

type Members = Parameters<typeof createDefinedAgentTeam>[0]["members"]

async function connected(mode: "late" | "implicit" | "peers") {
  const shared = source("shared")
  const other = source("isolated")
  const members: Members = [
    { agent: agent("author"), name: "writer", registry: other.registry, tools: false,
      sessionOptions: { conversationId: "author-chat" }, ...(mode === "peers" && { role: "peer" as const }) },
    { agent: agent("editor"), collaborationInstructions: "Explain what changed", description: "Reviewer",
      ...(mode !== "implicit" && { role: mode === "late" ? "lead" as const : "peer" as const }) },
  ]
  const defined = createDefinedAgentTeam({ registry: shared.registry, members, team: { id: "desk" },
    sessionOptions: { conversationId: "shared-chat" } })
  try {
    const opened = roster(defined.team)
    const names = defined.sessionNames()
    expect(Object.isFrozen(names)).toBe(true)
    expect(defined.session("writer")).toBe(defined.session("writer"))
    const missing = failure(() => defined.session("author"))
    const replies: string[] = []
    for (const name of ["writer", "editor", "writer"]) replies.push((await defined.run(name, "check")).text)
    return { names, missing, replies, opened, settled: roster(defined.team),
      shared: requests(shared.model), isolated: requests(other.model) }
  } finally {
    await defined.team.dispose()
  }
}

async function failed() {
  const { registry } = source("unused")
  const team = new AgentTeam({ id: "retry" })
  const attach = (members: Members) => createDefinedAgentTeam({ members, registry, team })
  const x = { agent: agent("x") }
  const y = { agent: agent("y") }
  try {
    const empty = failure(() => attach([]))
    const leads = failure(() => attach([{ ...x, role: "lead" }, { ...y, role: "lead" }]))
    const blank = failure(() => attach([{ ...x, name: "  " }]))
    const duplicate = failure(() => attach([x, y, { ...y, name: "x" }]))
    const remaining = team.members().map(m => m.name)
    return { empty, leads, blank, duplicate, remaining, reused: attach([x, y]).sessionNames() }
  } finally {
    await team.dispose()
  }
}

async function sample() {
  return { late: await connected("late"), implicit: await connected("implicit"),
    peers: await connected("peers"), errors: await failed() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("keeps defined sessions independent and rolls back failed team composition", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_defined.json"), "utf8"))
  expect(MANAGED_TEAM_FEATURES).toEqual({ collaboration: true })
  expect(await sample()).toEqual(expected)
})
