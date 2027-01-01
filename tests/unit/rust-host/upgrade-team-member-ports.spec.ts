import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"

const fixtures = dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json")
const path = join(fixtures, "team_member_ports.json")

async function local() {
  const model = new Script([])
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], model)
  const team = new AgentTeam({ id: "desk" })
  const agent = defineAgent({ id: "author", provider: "offline", model: "gpt-6-luna",
    instructions: "Answer.", compaction: false, mode: "basic" })
  const hooks: unknown[] = []
  const handler = (input: {
    hookEventName: string, agentId?: string, agentType?: string, task?: string, lastAssistantMessage?: string
  }) => {
    hooks.push([input.hookEventName, input.agentId, input.agentType, input.task ?? input.lastAssistantMessage])
  }
  const peer = { role: "peer" as const, agentType: "reviewer", lifecycleTask: "Read material." }
  const attach = (name: string, tools: boolean | "reporting") => agent.createSession({
    registry, conversationId: name + "-chat",
    lifecycleHooks: { SubagentStart: [{ handler }], SubagentStop: [{ handler }] },
    team: { name, team, tools, instructions: "Work as " + name + ".",
      ...(name === "reader" ? peer : { role: name === "lead" ? "lead" : "peer" }) },
  })
  try {
    const controls = [team.toolsFor("lead"), team.toolsFor("reader", "reporting")].map(tools => tools.map(t => t.name))
    const lead = attach("lead", true)
    const reader = attach("reader", "reporting")
    const watch = attach("watch", false)
    const prompts = ["lead", "reader", "watch", "guest"].map(name => team.instructionsFor(name))
    for (const session of [lead, reader, watch]) await session.run("check")
    await team.sendMessage({ from: "lead", target: "reader", message: "second" })
    await reader.runPending()
    const requests = model.requests.map(request => ({
      instructions: request.system, tools: request.tools?.map(tool => tool.name) ?? [],
    }))
    team.detach("reader")
    const detached = team.instructionsFor("reader")
    await team.sendMessage({ from: "lead", target: "watch", message: "update" })
    const before = team.messages().length
    const disposed: string[] = []
    team.subscribe(event => {
      if (event.type === "team-disposed") disposed.push(event.teamId)
    })
    await team.dispose()
    return { prompts, controls, requests, detached, before, after: team.messages().length, disposed, hooks }
  } finally { await team.dispose() }
}

it("shares attached instructions, explicit access and controls with independent calls", async () => {
  const expected = JSON.parse(readFileSync(path, "utf8"))
  expect(await local()).toEqual(expected.local)
})
