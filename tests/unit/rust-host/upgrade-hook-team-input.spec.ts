import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, defineAgent, type ManagedAgentTeamOptions } from "@alvin0/ai-agent-sdk-core/agent"
import { codeMode, createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { Script as LeadModel, answer, batch, call, tool } from "./upgrade-fixture"
import { gate, openScript, type Script } from "./team-script-fixture.ts"

type Entry = {
  toolName?: string
  hookEventName: string
  agentId?: string
  agentType?: string
  args?: unknown
  calls?: readonly { toolName: string }[]
  parentCallId?: string
}
function recording(rewrite: boolean) {
  const trace: unknown[] = []
  const handler = (e: Entry) => {
    trace.push([e.hookEventName, e.toolName ?? e.calls?.map(c => c.toolName), e.agentId ?? "-", e.agentType ?? "-",
      e.args === undefined ? null : JSON.parse(JSON.stringify(e.args)), e.parentCallId ?? "-"])
    if (rewrite && e.hookEventName === "PreToolUse" && e.toolName === "wait_agents") {
      return { updatedArgs: { targets: ["ann"], timeoutMs: 1500 } }
    }
    return undefined
  }
  const hooks = [{ handler(e: Entry) { handler(e) } }]
  const lifecycleHooks = {
    PreToolUse: [{ handler }], PostToolUse: hooks,
    PostToolUseFailure: hooks, PostToolBatch: hooks, PermissionRequest: hooks,
  }
  return { trace, lifecycleHooks }
}

function script(surface: string): Script {
  const ann = { name: "ann", task: "look" }
  const legacy = surface === "legacy"
  return { lead: [
    legacy ? ["spawn_agent", ann] : ["spawn_agents", { tasks: [{ ...ann, item_id: "review" }] }],
    ["wait_agents", {}],
    ["get_agent_result", { target: "ann" }],
    [legacy ? "send_message" : "send_input", { target: "ann", message: "more" }],
    ["wait_agents", { targets: ["ann"], ...legacy ? { timeoutMs: 1500 } : { timeout_ms: 1500 } }],
    ["close_agent", legacy ? { name: "ann" } : { target: "ann" }],
    { text: "end" },
  ] }
}

async function controls(surface: string, onTeam: boolean) {
  const { trace, lifecycleHooks } = recording(false)
  const { team } = openScript(script(surface), {
    modelToolSurface: surface, ...onTeam ? { lifecycleHooks } : { leadSessionOptions: { lifecycleHooks } },
  })
  try { await team.run("go"); return trace } finally { await team.dispose() }
}

async function policy(surface: string) {
  const { trace, lifecycleHooks } = recording(true)
  const { team, inputs } = openScript({ lead: [
    ["wait_agents", { bogus: 1 }], ["get_agent_result", {}], ["wait_agents", {}], { text: "end" },
  ] }, {
    modelToolSurface: surface, leadSessionOptions: {
      lifecycleHooks, interceptors: [{ name: "ask", before() { return { kind: "ask", reason: "sure?" } } }],
      approvals: { async request(e: Entry) { trace.push(["approve", e.toolName, e.args]); return "allow" } },
    },
  })
  try {
    await team.run("go")
    return { trace, invalid: inputs.filter(row => row.includes("INVALID_ARGUMENTS")) }
  } finally { await team.dispose() }
}

async function worker() {
  const { trace, lifecycleHooks } = recording(false)
  const workerTemplate = defineAgent({ id: "worker", provider: "offline", model: "gpt-6-luna",
    instructions: "Work.", tools: [tool()], compaction: false })
  const { team } = openScript({
    lead: [["spawn_agent", { name: "ann", task: "look" }], ["wait_agents", { targets: ["ann"] }], { text: "end" }],
    ann: [["t", {}], ["unknown", {}], { text: "seen" }],
  }, { workerTemplate, lifecycleHooks })
  try { await team.run("go"); return trace } finally { await team.dispose() }
}

// Keep all three on the package import. Mixing openScript's source module with a dist program
// loses the grant because the program is registered by object identity in its own SDK instance.
function programTeam(code: string, options: Pick<ManagedAgentTeamOptions, "lead" | "leadSessionOptions" |
  "lifecycleHooks">, busy?: ReturnType<typeof gate>, names?: string[][]) {
  const registry = new ModelRegistry()
  const spawn = call("lead-1", "spawn_agent", JSON.stringify({ name: "ann", task: "look" }))
  const parent = call(busy ? "lead-2" : "lead-1", code, JSON.stringify({ code: "go" }))
  const lead = new LeadModel([...(busy ? [batch(spawn)] : []), batch(parent), answer("end")])
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      if (request.system?.includes("Lead.")) {
        names?.push(request.tools?.map(t => "name" in t ? t.name : "-") ?? [])
        yield* lead.stream(request)
      } else {
        await busy?.passed()
        yield* answer("seen")
      }
    }
  }())
  const workerTemplate = defineAgent({ id: "worker", provider: "offline", model: "gpt-6-luna",
    instructions: "Work.", compaction: false })
  return createManagedAgentTeam({ registry, workerTemplate, delegationMode: "proactive",
    progressiveToolDisclosure: false, ...options })
}

async function program() {
  const names: string[][] = []
  const { trace, lifecycleHooks } = recording(false)
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
    trace.push(await bridge.call("wait_agents", {}))
    return { logs: [], result: "done" }
  } } })
  const lead = defineAgent({ id: "lead", provider: "offline", model: "gpt-6-luna",
    instructions: "Lead.", tools: [code], compaction: false })
  const team = programTeam(code.name, {
    lead, lifecycleHooks,
    leadSessionOptions: { experimentalPrograms: [{ tool: code.name, allow: ["wait_agents"], maxCalls: 2 }] },
  }, undefined, names)
  try {
    await team.run("go")
    expect(names).toEqual(expected.names)
    return trace
  } finally { await team.dispose() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const recordingFile = join(dirname(parity), "team_hook_input.json")
const expected = JSON.parse(readFileSync(recordingFile, "utf8")) as Record<string, unknown>

for (const surface of ["lean", "legacy"]) {
  it("presents checked controls to lead and team hooks on " + surface, async () => {
    expect(await controls(surface, false)).toEqual(expected[surface])
    expect(await controls(surface, true)).toEqual(expected[surface])
  })

  it("validates before asking and checks hook replacements on " + surface, async () => {
    expect(await policy(surface)).toEqual(surface === "lean" ? expected.policy : expected.legacyPolicy)
  })
}

it("keeps worker identity on ordinary calls and batches of unknown tools", async () => {
  const events = (await worker()).filter(row => {
    const [, name] = row as [string, string | string[]]
    return ["t", "unknown"].includes(String(name))
  })
  expect(events).toEqual(expected.worker)
})

it("checks a team control called by a program", async () => {
  expect(await program()).toEqual(expected.program)
})

it("orders provider code after the lead controls and before the deep-mode controls", async () => {
  const rows: string[][][] = []
  for (const mode of ["basic", "deep"] as const) {
    const names: string[][] = []
    const provider = codeMode({ executor: { id: "fixture", async execute() { return { logs: [], result: "done" } } } })
    const lead = defineAgent({ id: "lead", provider: "offline", model: "gpt-6-luna", mode,
      instructions: "Lead.", tools: [tool()], compaction: false,
      experimentalCodeMode: { provider, exposure: "both", toolName: "compute" } })
    const team = programTeam("compute", { lead }, undefined, names)
    try {
      await team.run("go")
      rows.push(names)
    } finally { await team.dispose() }
  }
  expect(rows).toEqual(expected.providerNames)
})

it("cancels a program waiting for a busy worker on the lead grant", async () => {
  const waiting = gate()
  const release = gate()
  const control = new AbortController()
  const trace: unknown[] = []
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
    const pending = bridge.call("wait_agents", { targets: ["ann"] })
    trace.push(await pending)
    return { logs: [], result: "done" }
  } } })
  const lead = defineAgent({ id: "lead", provider: "offline", model: "gpt-6-luna",
    instructions: "Lead.", tools: [code], compaction: false })
  const handler = (e: Entry) => {
    trace.push([e.hookEventName, e.toolName, e.parentCallId, e.agentId, e.agentType])
    if (e.toolName === "wait_agents") setTimeout(waiting.open, 10)
  }
  const team = programTeam(code.name, {
    lead, lifecycleHooks: { PreToolUse: [{ handler }], PostToolUseFailure: [{ handler }] },
    leadSessionOptions: { experimentalPrograms: [{ tool: code.name, allow: ["wait_agents"], maxCalls: 2 }] },
  }, release)
  try {
    const done = team.run("go", { signal: control.signal }).then(r => r.text, (e: Error) => e.message)
    await Promise.race([waiting.passed(), done])
    control.abort(new Error("finished waiting"))
    release.open()
    trace.push(await done)
  } finally { release.open(); await team.dispose() }
  expect(JSON.parse(JSON.stringify(trace))).toEqual(expected.cancel)
})
