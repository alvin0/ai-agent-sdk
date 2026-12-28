import { inspect } from "node:util"
import { it, expect } from "vitest"
import { createAgentRuntime, defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { answer, batch, call, fixture, Script, tool } from "./upgrade-fixture"
import { openScript } from "./team-script-fixture"

it("admits each batch worker whose task fits the mailbox", async () => {
  const tasks = ["a", "b", "c"].map(name => ({ name, task: "TASK-" + name + " do" }))
  const rows = []
  for (const limits of [{ maxMessages: 2, mailboxOverflow: "reject" }, { maxMessageBytes: 12 },
    { maxMailboxBytes: 30 }]) {
    const { team, inputs } = openScript({ lead: [["spawn_agents", { tasks, join: true }]] },
      { team: limits, progressiveToolDisclosure: true })
    try {
      await team.run("hi")
      await team.whenQuiet()
      const payload = inputs.find(text => text.startsWith("= "))
      const result = JSON.parse(payload!.slice(2)) as { workers: object[] }
      rows.push([result.workers, team.workers().map(worker => worker.name)])
    } finally { await team.dispose() }
  }
  expect(inspect(rows, { depth: null, sorted: true, compact: true, breakLength: 95 })
    .replace(/(.{100})/g, "$1\n")).toMatchInlineSnapshot(`
      "[ [ [ { status: 'running', target: 'a' },
            { status: 'running', target: 'b' },
            { error: 'A2A team reached its 2-message mailbox limit', status: 'failed', target: 'c' } ],
          [ 'a', 'b' ] ],
        [ [ { error: 'A2A message exceeds the 12-byte limit', status: 'failed', target: 'a' },
            { error: 'A2A message exceeds the 12-byte limit', status: 'failed', target: 'b' },
            { error: 'A2A message exceeds the 12-byte limit', status: 'failed', target: 'c' } ],
          [] ],
        [ [ { error: 'A2A team reached its 30-byte mailbox limit', status: 'failed', target: 'a' },
            { error: 'A2A team reached its 30-byte mailbox limit', status: 'failed', target: 'b' },
            { error: 'A2A team reached its 30-byte mailbox limit', status: 'failed', target: 'c' } ],
          [] ] ]"
    `)
})

it("ends a removed worker and parses team arguments before interception", async () => {
  const log: string[] = []
  const worker = "w"
  const { team } = openScript({ lead: [
    ["spawn_agent", { name: worker, task: "test" }],
    ["send_input", { target: worker, message: "hello", input: "extra" }],
    ["close_agent", { target: worker }],
  ] }, { progressiveToolDisclosure: true,
    leadSessionOptions: { interceptors: [{ name: "audit",
      before({ toolName }: { toolName: string }, next: () => unknown) { log.push(toolName); return next() } }] },
    workerSessionOptions: { lifecycleHooks: { SessionEnd: [{ handler() { log.push("end") } }] } },
  })
  try { await team.run("hi") } finally { await team.dispose() }
  expect(log).toMatchInlineSnapshot(`
    [
      "spawn_agent",
      "close_agent",
      "end",
    ]
  `)
})

it("retains the follow-up instructions at depth zero", async () => {
  const model = new Script([])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const lead = defineAgent({ id: "lead", instructions: "lead", provider: "p", model: "gpt-6-luna" })
  const team = createManagedAgentTeam({ registry, lead, maxDepth: 0 })
  try {
    await team.run("hi")
    const system = model.requests[0]?.system ?? ""
    expect([system.length, system.includes("Use send_input for follow-up work.")]).toMatchInlineSnapshot(`
      [
        1098,
        true,
      ]
    `)
  } finally { await team.dispose() }
})

async function sourced(fail: boolean) {
  const log: string[] = []
  const model = new Script([batch(call())])
  const provider = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(model) } })
  const runtime = await createAgentRuntime({ providers: [provider] })
  class Source {
    kind = "tool-source" as const
    apiVersion = 1 as const
    id = "source"
    #revision = "1"
    snapshot() {
      log.push("snapshot")
      if (fail) throw Error("source failed")
      return { revision: this.#revision, tools: [tool(undefined, "other")] }
    }
  }
  try {
    const agent = runtime.agent({ id: "a", instructions: "test", model: { id: "gpt-6-luna", provider: "p" },
      tools: [tool()], toolSources: [new Source()] })
    const session = agent.createSession({
      lifecycleHooks: { SessionStart: [{ handler() { log.push("start") } }],
        UserPromptSubmit: [{ handler() { log.push("prompt") } }] },
      spillStore: { async save() { throw Error("save") }, async read() { throw Error("read") },
        async search() { return [] } },
    })
    try { await session.run("hello") } catch (error) { log.push((error as Error).message) }
    await session.close()
    return [log, model.requests.map(request => request.tools?.map(t => t.name))]
  } finally { await runtime.close() }
}

it("captures runtime tools before lifecycle callbacks and before the spill reader", async () => {
  expect([await sourced(false), await sourced(true)]).toMatchInlineSnapshot(`
    [
      [
        [
          "snapshot",
          "start",
          "prompt",
        ],
        [
          [
            "t",
            "other",
            "read_tool_output",
          ],
          [
            "t",
            "other",
            "read_tool_output",
          ],
        ],
      ],
      [
        [
          "snapshot",
          "Agent run did not complete",
        ],
        [],
      ],
    ]
  `)
})

it("discovers sources before skills and inserts the source once after the code tool", async () => {
  const model = new Script([])
  const log: string[] = []
  const provider = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(model) } })
  const runtime = await createAgentRuntime({ providers: [provider] })
  try {
    const agent = runtime.agent({ id: "a", instructions: "test", model: { id: "gpt-6-luna", provider: "p" },
      tools: [tool()], toolSources: [{ kind: "tool-source", apiVersion: 1, id: "source",
        snapshot() { log.push("source"); return { revision: "1", tools: [tool(undefined, "other")] } } }],
      experimentalCodeMode: { exposure: "both", provider: {
        id: "local", createTool({ name }) { return tool(undefined, name) },
      } },
    })
    const session = agent.createSession({
      skills: [{ kind: "skill-provider", id: "skill", async list() { log.push("skills"); return [] },
        async load() { throw Error("load") } }],
      spillStore: { async save() { throw Error("save") }, async read() { throw Error("read") },
        async search() { return [] } },
    })
    await session.run("hi")
    await session.close()
    expect([log, model.requests[0]?.tools?.map(t => t.name)]).toMatchInlineSnapshot(`
      [
        [
          "source",
          "skills",
        ],
        [
          "t",
          "load_skill",
          "search_skill_resources",
          "read_skill_resource",
          "run_code",
          "other",
          "read_tool_output",
        ],
      ]
    `)
  } finally { await runtime.close() }
})

it("uses the managed lead finalization default and respects overrides", async () => {
  const rows = []
  for (const runtimeLimits of [{}, { finalizeSteps: 0 }, { finalizeSteps: 2 }]) {
    const model = new Script([batch(), answer("draft")])
    const lead = defineAgent({ id: "lead", provider: "p", model: "gpt-6-luna", instructions: "work",
      mode: "deep", maxTurns: 3, tools: [tool()] })
    const registry = new ModelRegistry()
    registry.registerAdapter(["p"], model)
    const workerTemplate = defineAgent({ id: "template", provider: "p", model: "gpt-6-luna",
      instructions: "template", tools: [tool()] })
    const team = createManagedAgentTeam({ registry, lead, workerTemplate, leadSessionOptions: { runtimeLimits } })
    try {
      const result = await team.run("test")
      rows.push([model.requests.length, result.text])
    } finally { await team.dispose() }
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        3,
        "ok",
      ],
      [
        3,
        "ok",
      ],
      [
        4,
        "ok",
      ],
    ]
  `)
})

it("stops collecting summary usage at the first refused chunk", async () => {
  const rows = []
  for (const limits of [{ maxSummaryResponseBytes: 10 }, { maxSummaryStreamEvents: 1 }, {}]) {
    const compaction = { maxInputTokens: 1000, retainTokens: 20, ...limits }
    const f = await fixture({ runtime: true, slow: true, def: { compaction },
      replies: [answer(), answer("short"), answer("continued")] })
    await f.run("one two three four five six seven eight nine ten ".repeat(180))
    const chunks: string[] = []
    f.model.beforeChunk = chunk => { if (f.model.requests.length === 2) chunks.push(chunk.type) }
    const r = await f.run()
    rows.push([chunks, r.text, r.report.usage.coverage.complete, r.report.usage.coverage.missing])
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        [
          "block-start",
        ],
        "continued",
        1,
        1,
      ],
      [
        [
          "block-start",
          "text-delta",
        ],
        "continued",
        1,
        1,
      ],
      [
        [
          "block-start",
          "text-delta",
          "block-end",
          "usage",
          "finish",
        ],
        "continued",
        2,
        0,
      ],
    ]
  `)
})
