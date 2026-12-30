import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelRegistry, type GenerateOptions, type StreamChunk } from "../../../packages/core/src/index.ts"
import { defineAgent, defineTool } from "../../../packages/core/src/agent/index.ts"
import { openScript, ScriptModel } from "./team-script-fixture.ts"

class Inspect extends ScriptModel {
  readonly views: unknown[] = []

  override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
    const { system = "", tools = [] } = input
    const worker = system.includes("managed worker 'alpha'")
    const messages = input.messages.filter(message => message.role === "user")
      .flatMap(message => message.content.map(block => block.type === "text" ? block.text : ""))
      .map(text => text.replace(/^A2A message [0-9a-f-]{36} from lead:$/, "A2A message <id> from lead:"))
    const prompt = system.replace(/in team '[0-9a-f-]{36}'/g, "in team '<id>'")
    this.views.push({ system: prompt, tools: tools.map(tool => tool.name).sort(), messages: worker ? messages : [] })
    yield { type: "text-delta", index: 0, text: worker ? "checked" : "end" }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

const reviewer = {
  name: "reviewer", description: "Read only", whenToUse: "Review changes", instructions: "Check all files",
  tools: ["inspect"], context: "fresh",
}

function teamFor(kind: string) {
  const model = new Inspect({ alpha: [{ text: "checked" }], lead: [{ text: "end" }] })
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], model)
  const tools = ["inspect", "edit"].map(name => defineTool({
    name, description: name, parameters: { type: "object", properties: {} }, execute: () => "unused",
  }))
  const workerTemplate = defineAgent({
    id: "worker", provider: "offline", model: "gpt-6-luna", instructions: "Work.", compaction: false, tools,
  })
  const generated = ["inherited", "isolated"].includes(kind)
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Lead.", compaction: false, tools,
  })
  const { team } = openScript({}, {
    registry,
    ...generated ? { lead, workerTemplate: undefined, inheritLeadTools: kind === "inherited" } : { workerTemplate },
    roles: kind === "duplicate" ? [reviewer, reviewer] : [reviewer],
    delegationMode: kind === "explicit" ? "explicit" : "proactive",
    workerTeamTools: kind === "disabled" ? false : "full",
    leadOnlyTools: kind === "filtered" || generated ? ["edit"] : [],
    maxSpecialtyBytes: 16,
    maxTaskBytes: kind === "length" ? 5 : 65536,
    modelToolSurface: kind === "legacy" ? "legacy" : "lean",
  })
  return { team, views: model.views }
}

async function example(kind: string) {
  const { team, views } = teamFor(kind)
  try {
    const role = ["explicit", "restricted"].includes(kind) ? "reviewer" : undefined
    await team.spawn({
      name: "alpha", task: "Review", specialty: kind === "long" ? "a".repeat(17) : "docs",
      ...role && { role }, ...kind === "unknown" && { role: "absent" },
    })
    await team.team.whenIdle("alpha")
    await team.run("report")
    return { kind, views }
  } finally { await team.dispose() }
}

async function exercise() {
  const rows = []
  for (const kind of ["restricted", "explicit", "disabled", "filtered", "unknown", "long", "duplicate",
    "inherited", "isolated", "length", "legacy"]) {
    rows.push(await example(kind).catch((error: Error) => ({ kind, error: error.message })))
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_roles.json"), "utf8"))
it("applies roles, delegation policy and tool permissions at worker admission", async () => {
  expect(await exercise()).toEqual(expected)
})
