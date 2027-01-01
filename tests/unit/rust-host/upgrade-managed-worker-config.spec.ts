import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, defineAgent, type GenerateOptions, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, tool } from "./upgrade-fixture"

class Worker extends ModelAdapter {
  readonly requests: GenerateOptions[] = []
  constructor(readonly turns = 0, readonly submit = false) { super() }
  override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
    this.requests.push(request)
    const n = this.requests.length
    if (n <= this.turns) yield* batch(call("t" + n))
    else if (this.submit && n === this.turns + 1) {
      yield* batch(call("submit", "submit_result", JSON.stringify({ summary: "REPORT", evidence: ["read"] })))
    } else yield* answer("REPORT")
  }
}

function lead(adapter: ModelAdapter, extra: object = {}) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], adapter)
  return { registry, lead: defineAgent({ id: "lead", instructions: "Lead.", provider: "p", model: "gpt-6-luna",
    compaction: false, ...extra }) }
}

async function worker(model: Worker, definition: object, options: object) {
  const team = createManagedAgentTeam({ ...lead(model, definition), ...options })
  try {
    await team.spawn({ name: "alpha", task: "read", context: "fresh" })
    const result = await team.awaitWorker("alpha")
    if (!result) throw new Error("worker result missing")
    const { succeeded, text } = result
    return { succeeded, text, tools: model.requests.map(r => r.tools?.map(t => t.name) ?? []) }
  } finally { await team.dispose() }
}

function deep(options: object, submit = false) {
  return worker(new Worker(3, submit), { mode: "deep", maxTurns: 3, tools: [tool()] }, options)
}

function codeMode(name?: string, options: object = { leadOnlyTools: [name ?? "run_code"] }) {
  const read = tool(undefined, "read_file")
  const provider = { id: "fixture", createTool: ({ name }: { name: string }) => ({ ...read, name }) }
  const experimentalCodeMode = name ? { toolName: name, provider } : { provider }
  return worker(new Worker(), { tools: [read], experimentalCodeMode }, options)
}

async function guarded(other: boolean) {
  const tools = [tool(undefined, "deploy")]
  if (other) tools.push(tool(undefined, "publish"))
  try {
    const team = createManagedAgentTeam({ ...lead(new Worker()), leadOnlyTools: ["deploy"],
      leadSessionOptions: { approvals: { async request() { return "allow" as const } }, tools } })
    await team.dispose()
    return "created"
  } catch (error) { return String(error) }
}

async function sample() {
  return {
    copied: await deep({}), explicit: await deep({ leadSessionOptions: {} }),
    disabled: await deep({ workerSessionOptions: { runtimeLimits: { finalizeSteps: 0 } } }),
    limited: await deep({ workerSessionOptions: { runtimeLimits: { finalizeSteps: 1 } } }),
    submitted: await deep({}, true), stripped: await codeMode("run_code", { inheritLeadTools: false }),
    allowed: await codeMode("run_code", {}),
    defaultCode: await codeMode(), code: await codeMode("run_code"), custom: await codeMode("program"),
    leadOnly: await guarded(false), inherited: await guarded(true),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("keeps worker finalization and application tools when filtering the lead's capabilities", async () => {
  const expected = readFileSync(join(dirname(parity), "managed_worker_config.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
