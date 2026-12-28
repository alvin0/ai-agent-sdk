import { expect, it } from "vitest"
import { codeMode } from "@alvin0/ai-agent-sdk-code-mode"
import { defineAgent, defineSkill, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentTeam, createManagedAgentTeam, History, runTurn } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, Script, tool } from "./upgrade-fixture"
import { direct } from "./upgrade-direct-fixture"

const config = { provider: "p", model: "gpt-6-luna" }
const agent = { ...config, id: "lead", instructions: "Work" }

it("includes a tool-only model reply in the span before the assistant event", async () => {
  const f = direct("runAgent", [batch()])
  await f.run({ config })
  expect(f.events.find(e => e.type === "span-end")?.output).toMatchInlineSnapshot(`
    {
      "commentary": [],
      "reasoning": [],
      "text": "",
      "toolCalls": 1,
    }
  `)
})

it("reports a non-list contextSections field by name", () => {
  const registry = new ModelRegistry()
  let failure
  try {
    defineAgent(agent).createSession({ registry, contextSections: {} as never })
  } catch (error) {
    // The published 0.1.19 bundle shortens the source parameter to t.
    failure = String(error).replace(/^TypeError: t\.map /, "TypeError: contextSections.map ")
  }
  expect(failure).toMatchInlineSnapshot(`"TypeError: contextSections.map is not a function"`)
})

it("rejects consumer return when the adapter ignores cancellation", async () => {
  const registry = { async *stream() {
    yield { type: "text-delta", text: "partial", index: 0 }
    await new Promise<void>(() => {})
  } } as unknown as ModelRegistry
  const stream = runTurn({ config, registry, history: new History(), teardownTimeoutMs: 15 })
  const cursor = stream[Symbol.asyncIterator]()
  while ((await cursor.next()).value?.type !== "text-delta") { /* drain */ }
  const reason = await cursor.return!().catch((error: { code: string }) => error.code)
  expect(reason).toMatchInlineSnapshot(`"TURN_TEARDOWN_TIMEOUT"`)
})

it("clears linked transports and protects replacement links from old disposers", async () => {
  const team = new AgentTeam()
  const transport = { protocol: "test", agentId: "remote",
    async send() { return { kind: "message" as const, text: "ok", contextId: "id", succeeded: true } } }
  const unlink = team.linkAgent({ name: "remote", transport })
  unlink()
  const release = team.linkAgent({ name: "remote", transport })
  unlink()
  const active = team.members().length
  release()
  await team.dispose()
  unlink()
  expect([active, team.members().length]).toMatchInlineSnapshot(`
    [
      1,
      0,
    ]
  `)
})

it("keeps skills in the initial prompt prefix on disclosure", async () => {
  const rows = []
  for (const options of [{}, { progressiveToolDisclosure: false }, { modelToolSurface: "legacy" as const }]) {
    const registry = new ModelRegistry()
    const model = new Script([])
    registry.registerAdapter(["p"], model)
    const skill = defineSkill({ id: "a", name: "A", description: "a", whenToUse: "now", instructions: "Go" })
    const lead = defineAgent({ ...agent, skills: [skill] })
    const team = createManagedAgentTeam({ ...options, registry, lead, autoLeadCoordination: false })
    const names = () => model.requests.at(-1)?.tools?.map(t => t.name)
    try {
      await team.run("first")
      const initial = names()!
      const worker = await team.spawn({ task: "task" })
      await team.awaitWorker(worker.name)
      await team.run("next")
      rows.push([initial, names()])
    } finally { await team.dispose() }
  }
  expect(rows.map(row => row.map(names => names?.join(",").match(/.{1,78}/g)))).toMatchInlineSnapshot(`
    [
      [
        [
          "spawn_agent,spawn_agents,load_skill,search_skill_resources,read_skill_resource",
        ],
        [
          "spawn_agent,spawn_agents,load_skill,search_skill_resources,read_skill_resource",
          ",close_agent,send_input,wait_agents,get_agent_result,progress_updates",
        ],
      ],
      [
        [
          "spawn_agent,spawn_agents,close_agent,load_skill,search_skill_resources,read_sk",
          "ill_resource,send_input,wait_agents,get_agent_result",
        ],
        [
          "spawn_agent,spawn_agents,close_agent,load_skill,search_skill_resources,read_sk",
          "ill_resource,send_input,wait_agents,get_agent_result,progress_updates",
        ],
      ],
      [
        [
          "spawn_agent,spawn_agents,close_agent,load_skill,search_skill_resources,read_sk",
          "ill_resource,list_agents,get_agent_result,send_message,followup_task,wait_agen",
          "ts",
        ],
        [
          "spawn_agent,spawn_agents,close_agent,load_skill,search_skill_resources,read_sk",
          "ill_resource,list_agents,get_agent_result,send_message,followup_task,wait_agen",
          "ts,progress_updates",
        ],
      ],
    ]
  `)
})

it("places the code tool after the team controls in the lead catalog and request", async () => {
  const registry = new ModelRegistry()
  const model = new Script([])
  registry.registerAdapter(["p"], model)
  const provider = codeMode({ executor: { id: "fixture", async execute() { return { logs: [], result: 1 } } } })
  const lead = defineAgent({ ...agent, tools: [tool()], experimentalCodeMode: { provider } })
  const team = createManagedAgentTeam({ registry, lead })
  try {
    await team.run("work")
    expect([team.lead.effectiveCatalog()?.schemas().map(t => t.name), model.requests[0]?.tools?.map(t => t.name)])
      .toMatchInlineSnapshot(`
        [
          [
            "t",
            "spawn_agent",
            "spawn_agents",
            "run_code",
          ],
          [
            "spawn_agent",
            "spawn_agents",
            "run_code",
          ],
        ]
      `)
  } finally { await team.dispose() }
})
