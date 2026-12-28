import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentTeam, createManagedAgentTeam, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, Script } from "./upgrade-fixture"

class Custom extends AgentTeam {
  readonly calls: string[] = []
  override instructionsFor(member: string) { return "custom prompt for " + member }
  override toolsFor(...args: Parameters<AgentTeam["toolsFor"]>): ReturnType<AgentTeam["toolsFor"]> {
    const execute = () => { this.calls.push(args[0]); return "yes" }
    const original = super.toolsFor(...args)
    const added = defineTool({ name: "mine", description: "from application", parameters: {}, execute })
    return [...original.filter(t => t.name !== "send_message").map(t => t.name === "wait_agents"
      ? { ...t, description: "custom wait", execute } : t), added]
  }
}

async function run(modelToolSurface: "legacy" | "lean") {
  const team = new Custom({ id: "team" })
  const registry = new ModelRegistry()
  const test = modelToolSurface === "legacy"
  const first = batch(call("read", "mine"))
  const wait = batch(call("wait", "wait_agents", '{"targets":["worker"],"timeoutMs":60}'))
  const adapter = new Script(test ? [first, answer(), first, wait, answer()] : [answer(), wait, answer()])
  registry.registerAdapter(["p"], adapter)
  const agent = (id: string) => defineAgent({ id, provider: "p", model: "gpt-6-luna", instructions: "x" })
  const managed = createManagedAgentTeam({ team, registry, lead: agent("lead"), workerTemplate: agent("w"),
    modelToolSurface, progressUpdates: false })
  try {
    await managed.spawn({ name: "worker", task: "go" })
    await managed.whenQuiet()
    await managed.run("hello")
    const log = adapter.requests.map(o => [
      o.system?.match(/custom prompt for \w+/)?.[0],
      o.tools?.some(t => t.name === "mine"),
      o.tools?.some(t => t.name === "send_message"),
      o.tools?.some(t => "description" in t && t.description === "custom wait"),
    ])
    return [team.calls, log]
  } finally { await managed.dispose() }
}

it("uses the legacy application prompt, grant list and tool bodies for a lead and a worker", async () => {
  expect(await run("legacy")).toMatchInlineSnapshot(`
    [
      [
        "worker",
        "lead",
        "lead",
      ],
      [
        [
          "custom prompt for worker",
          true,
          false,
          false,
        ],
        [
          "custom prompt for worker",
          true,
          false,
          false,
        ],
        [
          "custom prompt for lead",
          true,
          false,
          true,
        ],
        [
          "custom prompt for lead",
          true,
          false,
          true,
        ],
        [
          "custom prompt for lead",
          true,
          false,
          true,
        ],
      ],
    ]
  `)
})

it("uses the overridden waiter behind the lean wait tool", async () => {
  expect(await run("lean")).toMatchInlineSnapshot(`
    [
      [
        "lead",
      ],
      [
        [
          undefined,
          false,
          false,
          false,
        ],
        [
          undefined,
          false,
          false,
          false,
        ],
        [
          undefined,
          false,
          false,
          false,
        ],
      ],
    ]
  `)
})

it("projects a custom public wait result for the lean model", async () => {
  class Waiter extends AgentTeam {
    override toolsFor(...args: Parameters<AgentTeam["toolsFor"]>): ReturnType<AgentTeam["toolsFor"]> {
      const execute = (input: unknown) => {
        const timeout = (input as { timeoutMs?: number }).timeoutMs
        return { results: [{ worker: "worker", status: "completed", text: "from application " + timeout }],
          timedOut: false }
      }
      return super.toolsFor(...args).map(t => t.name === "wait_agents" ? { ...t, execute } : t)
    }
  }
  const team = new Waiter({ id: "custom" })
  const registry = new ModelRegistry()
  const wait = batch(call("w", "wait_agents", '{"targets":["worker"],"timeout_ms":1200}'))
  const adapter = new Script([answer(), wait, answer()])
  registry.registerAdapter(["p"], adapter)
  const agent = (id: string) => defineAgent({ id, provider: "p", model: "gpt-6-luna", instructions: "x" })
  const managed = createManagedAgentTeam({ team, registry, lead: agent("lead"), workerTemplate: agent("w"),
    progressUpdates: false })
  try {
    await managed.spawn({ name: "worker", task: "go" })
    await managed.whenQuiet()
    await managed.run("hello")
    const request = JSON.stringify(adapter.requests.at(-1)?.messages)
    expect(["from application 1200", "timed_out", "target", "result"].map(key => request.includes(key)))
      .toMatchInlineSnapshot(`
        [
          true,
          true,
          true,
          true,
        ]
      `)
  } finally { await managed.dispose() }
})
