import { inspect } from "node:util"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentMemory, createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { direct, entries } from "./upgrade-direct-fixture"
import { answer, batch, call, fixture, rejected, Script, skills, tool } from "./upgrade-fixture"

class Hooks {
  #log: string[]
  constructor(log: string[]) { this.#log = log }
  beforeStep() { this.#log.push("step") }
  checkpoint() { this.#log.push("checkpoint") }
  afterToolBatch() { this.#log.push("batch") }
  onTurnEnd() { this.#log.push("end") }
}
class Section {
  #id = "inherited"
  get id() { return this.#id }
  resolve() { return "section-" + this.#id }
}
class Registration {
  #log: string[]
  constructor(log: string[]) { this.#log = log }
  handler() { this.#log.push("start") }
}
function options(log: string[]) {
  return { contextSections: [new Section()], hooks: new Hooks(log),
    lifecycleHooks: { SessionStart: [new Registration(log)] } }
}

it("reads inherited sections, hooks and lifecycle entries with their receivers", async () => {
  const rows = []
  for (const entry of entries) {
    const log: string[] = []
    const run = direct(entry, [batch()])
    await run.run(options(log))
    rows.push([log, JSON.stringify(run.model.requests[0]).includes("section-inherited")])
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        [],
        false,
      ],
      [
        [
          "start",
          "step",
          "batch",
          "step",
          "end",
        ],
        false,
      ],
    ]
  `)
})

it("uses a session observer with lifecycle hooks unless the caller supplies one", async () => {
  const log: string[] = []
  const observe = (name: string) => (event: { type: string }) => {
    if (event.type === "turn-end") log.push(name)
  }
  const f = await fixture({ session: { ...options(log), onEvent: observe("session") } })
  await f.session.run("one")
  await f.session.run("two", { onEvent: observe("invocation") })
  expect(log).toMatchInlineSnapshot(`
    [
      "start",
      "step",
      "session",
      "step",
      "invocation",
    ]
  `)
})

const define = (id: string) => defineAgent({
  id, provider: "p", model: "gpt-6-luna", instructions: id, tools: [tool()] })
function open(model: Script, settings: object) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  return createManagedAgentTeam({ registry, lead: define("lead"), workerTemplate: define("template"), ...settings })
}
const noUsage = () => answer().filter(chunk => chunk.type !== "usage")

async function exercise(level: string, settings: object, model: Script) {
  const worker = level === "factory"
    ? { workerSessionOptionsFactory: () => settings } : { workerSessionOptions: settings }
  const team = open(model, level === "lead" ? { leadSessionOptions: settings } : worker)
  try {
    if (level === "lead") await team.run("hello")
    else {
      await team.spawn({ name: "a", task: "do a" })
      await team.awaitWorker("a")
    }
  } finally { await team.dispose() }
}

it("uses class hooks, estimators and session observers on lead and workers", async () => {
  const rows = []
  for (const level of ["lead", "worker", "factory"]) {
    const log: string[] = []
    class Estimator {
      id = "local"
      #calls = 0
      estimate() {
        log.push("estimate " + ++this.#calls)
        return { inputTokens: 5, outputTokens: 3 }
      }
    }
    const model = new Script([batch().filter(chunk => chunk.type !== "usage"), noUsage()])
    await exercise(level, { ...options(log), usagePolicy: { onMissing: "estimate", estimator: new Estimator() },
      runtimeLimits: { maxTotalTokens: 90000 },
      onEvent(event: { type: string }) { if (event.type === "turn-end") log.push("observed") } }, model)
    rows.push([level, model.requests.length, log])
  }
  expect(inspect(rows, { depth: null, sorted: true, compact: true, breakLength: 95 })
    .replace(/(.{100})/g, "$1\n")).toMatchInlineSnapshot(`
      "[ [ 'lead', 2, [ 'start', 'step', 'estimate 1', 'step', 'estimate 2', 'end', 'observed' ] ],
        [ 'worker',
          2,
          [ 'start', 'checkpoint', 'estimate 1', 'checkpoint', 'checkpoint', 'estimate 2', 'end', 'observe
      d' ] ],
        [ 'factory',
          2,
          [ 'start', 'checkpoint', 'estimate 1', 'checkpoint', 'checkpoint', 'estimate 2', 'end', 'observe
      d' ] ] ]"
    `)
})

it("enforces request limits on workers including factory options", async () => {
  const rows = []
  for (const level of ["worker", "factory"]) {
    const model = new Script([])
    await exercise(level, { runtimeLimits: { maxModelRequestBytes: 10 } }, model)
    rows.push(model.requests.length)
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      0,
      0,
    ]
  `)
})

it("uses lead memory and preserves the tool order during compaction", async () => {
  const rows = []
  for (const level of ["lead", "worker"]) {
    const model = new Script([batch()])
    const memory = new AgentMemory([{ kind: "fact", content: "remember me" }])
    await exercise(level, { memory, spillStore: { async save() {}, async read() {}, async search() {} },
      compaction: { auto: true, maxInputTokens: 60, thresholdRatio: 0.5, retainTokens: 10 } }, model)
    rows.push([JSON.stringify(model.requests[0]?.messages).includes("remember me"),
      model.requests.map(r => [r.maxTokens, r.tools?.map(t => t.name)])])
  }
  expect(inspect(rows, { depth: null, sorted: true, compact: true, breakLength: 95 })
    .replace(/(.{100})/g, "$1\n")).toMatchInlineSnapshot(`
      "[ [ true,
          [ [ undefined, [ 't', 'spawn_agent', 'spawn_agents', 'read_tool_output' ] ],
            [ 4096, [ 't', 'spawn_agent', 'spawn_agents', 'read_tool_output' ] ],
            [ undefined, [ 't', 'spawn_agent', 'spawn_agents', 'read_tool_output' ] ] ] ],
        [ true,
          [ [ undefined, [ 't', 'send_input', 'read_tool_output' ] ],
            [ 4096, [ 't', 'send_input', 'read_tool_output' ] ],
            [ undefined, [ 't', 'send_input', 'read_tool_output' ] ] ] ] ]"
    `)
})

it("reports usage and tool ledger errors in occurrence order", async () => {
  const usagePolicy = { onMissing: "fail" }
  const team = open(new Script([noUsage()]), { leadSessionOptions: { usagePolicy } })
  const rows = []
  try {
    const failed = await rejected(team.run("hello"))
    rows.push(failed.report.errors.map(error => error.code))
  } finally { await team.dispose() }
  const f = await fixture({ replies: [batch(call("a"), call("b"))], session: { ledgerLimits: { maxToolCalls: 1 } } })
  rows.push((await rejected(f.run())).report.errors.map(error => error.code))
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "USAGE_REQUIRED",
        "USAGE_MISSING",
        "USAGE_REQUIRED",
        "USAGE_REQUIRED",
      ],
      [
        "LEDGER_LIMIT_EXCEEDED",
      ],
    ]
  `)
})

it("keeps specific option validation errors", async () => {
  const errors = []
  for (const settings of [
    { team: { mailboxOverflow: "drop-oldest" } },
    { team: { maxMetadataBytes: 5 } },
    { leadSessionOptions: { memory: { seed: [] } } },
    { leadSessionOptions: { runtimeLimits: { repeatToolLimit: 1, repeatToolWarningAt: 2 } } },
  ]) {
    try { await open(new Script([]), settings).dispose() }
    catch (e) { errors.push((e as Error).message) }
  }
  expect(errors).toMatchInlineSnapshot(`
    [
      "mailboxOverflow must be reject or evict-oldest",
      "member instructions must not exceed 5 bytes",
      "unsupported agent memory snapshot",
      "agent runtimeLimits.repeatToolLimit must be >= repeatToolWarningAt",
    ]
  `)
})

it("counts outstanding concurrent tools at ledger refusal", async () => {
  const f = await fixture({ replies: [batch(call("one"), call("two"), call("three"))],
    def: { tools: [tool(undefined, "t", true)] }, session: { ledgerLimits: { maxToolCalls: 2 } } })
  const failed = await rejected(f.run())
  expect(failed.report.errors.map(error => error.code)).toMatchInlineSnapshot(`
    [
      "LEDGER_LIMIT_EXCEEDED",
      "OPERATION_TERMINAL_MISSING",
      "OPERATION_TERMINAL_MISSING",
    ]
  `)
})

it("orders team, skill and spill tools on each member", async () => {
  const rows = []
  for (const level of ["lead", "worker", "factory"]) {
    const model = new Script([answer()])
    await exercise(level, { skills: skills(async () => []),
      spillStore: { async save() {}, async read() {}, async search() {} } }, model)
    rows.push([level, model.requests[0]?.tools?.map(t => t.name)])
  }
  expect(inspect(rows, { depth: null, breakLength: 95 })).toMatchInlineSnapshot(`
    "[
      [
        'lead',
        [
          't',
          'spawn_agent',
          'spawn_agents',
          'load_skill',
          'search_skill_resources',
          'read_skill_resource',
          'read_tool_output'
        ]
      ],
      [
        'worker',
        [
          't',
          'load_skill',
          'search_skill_resources',
          'read_skill_resource',
          'send_input',
          'read_tool_output'
        ]
      ],
      [
        'factory',
        [
          't',
          'load_skill',
          'search_skill_resources',
          'read_skill_resource',
          'send_input',
          'read_tool_output'
        ]
      ]
    ]"
  `)
})

it("reads inherited basic agent hooks only through the lifecycle wrapper", async () => {
  const log: string[] = []
  class Recovery extends Hooks {
    #log = log
    onRequestError() { this.#log.push("error") }
  }
  for (const config of [{}, { lifecycleHooks: {} }]) {
    const run = direct("runAgent", [batch(), () => { throw Error("broken") }])
    await run.run({ ...config, hooks: new Recovery(log) })
    log.push("done")
  }
  expect(log).toMatchInlineSnapshot(`
    [
      "done",
      "step",
      "batch",
      "step",
      "end",
      "done",
    ]
  `)
})

async function managedCodeCatalogs() {
  class Provider {
    id = "local"
    #log: string[] = []
    createTool({ name }: { name: string }) {
      this.#log.push(name)
      return tool(undefined, name)
    }
  }
  const rows = []
  for (const level of ["lead", "worker", "factory"]) {
    const model = new Script([])
    const agent = defineAgent({ id: "code", provider: "p", model: "gpt-6-luna", instructions: "work",
      tools: [tool()], experimentalCodeMode: { provider: new Provider(), toolName: "compute", exposure: "both" } })
    const settings = { skills: skills(async () => []), spillStore: {
      async save() {}, async read() {}, async search() {},
    } }
    const worker = level === "factory"
      ? { workerSessionOptionsFactory: () => settings } : { workerSessionOptions: settings }
    const team = open(model, level === "lead" ? { lead: agent, leadSessionOptions: settings }
      : { workerTemplate: agent, inheritLeadTools: false, ...worker })
    try {
      if (level === "lead") await team.run("test")
      else {
        await team.spawn({ name: "a", task: "test" })
        await team.awaitWorker("a")
      }
      rows.push([level, model.requests[0]?.tools?.map(t => t.name)])
    } finally { await team.dispose() }
  }
  return rows
}

it("keeps the code tool behind managed tools and skills", async () => {
  const rows = await managedCodeCatalogs()
  expect(inspect(rows, { depth: null, breakLength: 88 })).toMatchInlineSnapshot(`
    "[
      [
        'lead',
        [
          't',
          'spawn_agent',
          'spawn_agents',
          'load_skill',
          'search_skill_resources',
          'read_skill_resource',
          'compute',
          'read_tool_output'
        ]
      ],
      [
        'worker',
        [
          't',
          'load_skill',
          'search_skill_resources',
          'read_skill_resource',
          'send_input',
          'compute',
          'read_tool_output'
        ]
      ],
      [
        'factory',
        [
          't',
          'load_skill',
          'search_skill_resources',
          'read_skill_resource',
          'send_input',
          'compute',
          'read_tool_output'
        ]
      ]
    ]"
  `)
})
