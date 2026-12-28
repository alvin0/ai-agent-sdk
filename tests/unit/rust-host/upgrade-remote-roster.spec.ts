import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentTeam } from "../../../packages/core/src/agent/index.ts"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call, Script } from "./upgrade-fixture"
import { openScript } from "./team-script-fixture"

function link(sent: string[]) {
  return { name: "peer", description: "remote", transport: {
    protocol: "test", agentId: "worker",
    async send(input: { sender: string }) {
      sent.push(input.sender)
      return { kind: "message" as const, succeeded: true, text: "received", contextId: "1" }
    },
  } }
}

it("carries a link into the managed roster and honors the original unlink", async () => {
  const surface = new AgentTeam()
  const sent: string[] = []
  const unlink = surface.linkAgent(link(sent))
  const { team, inputs } = openScript({ lead: [
    ["list_agents", {}],
    ["followup_task", { target: "peer", message: "go" }],
    ["wait_agents", { targets: ["peer"], timeoutMs: 10000 }],
    ["get_agent_result", { target: "peer" }],
  ] }, { modelToolSurface: "legacy", team: surface, progressUpdates: false })
  try {
    const initial = surface.snapshot().members.find(m => m.name === "peer")
    await team.run("hi")
    const answers = inputs.filter(x => x.startsWith("= ")).map(x => JSON.parse(x.slice(2)) as object)
    const evidence = answers.map(x => JSON.stringify(x).match(/peer|received|completed|accepted/g))
    unlink()
    expect([initial?.runs, initial?.status, sent, evidence, surface.members().map(m => m.name)])
      .toMatchInlineSnapshot(`
        [
          0,
          "idle",
          [
            "lead",
          ],
          [
            [
              "peer",
              "peer",
            ],
            [
              "accepted",
              "peer",
              "received",
            ],
            [
              "peer",
              "peer",
              "peer",
              "completed",
              "received",
              "peer",
            ],
            [
              "peer",
              "peer",
              "completed",
              "completed",
              "received",
            ],
          ],
          [
            "lead",
          ],
        ]
      `)
  } finally { await team.dispose() }
})

it("keeps the disclosed lean controls after the remote peer leaves", async () => {
  const registry = new ModelRegistry()
  const model = new Script([batch(call("a", "get_agent_result", '{"target":"peer"}'))])
  registry.registerAdapter(["p"], model)
  const agent = (id: string) => defineAgent({ id, provider: "p", model: "gpt-6-luna", instructions: "test" })
  const team = createManagedAgentTeam({ registry, lead: agent("lead"), workerTemplate: agent("worker"),
    progressUpdates: false })
  try {
    const unlink = team.team.linkAgent(link([]))
    await team.run("hi")
    unlink()
    await team.run("more")
    expect(model.requests.map(request => request.tools?.map(t => t.name))).toMatchInlineSnapshot(`
      [
        [
          "spawn_agent",
          "spawn_agents",
          "close_agent",
          "send_input",
          "wait_agents",
          "get_agent_result",
        ],
        [
          "spawn_agent",
          "spawn_agents",
          "close_agent",
          "send_input",
          "wait_agents",
          "get_agent_result",
        ],
        [
          "spawn_agent",
          "spawn_agents",
          "close_agent",
          "send_input",
          "wait_agents",
          "get_agent_result",
        ],
      ]
    `)
  } finally { await team.dispose() }
})
