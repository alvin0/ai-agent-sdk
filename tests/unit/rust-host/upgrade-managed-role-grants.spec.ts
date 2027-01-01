import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelRegistry, defineAgent } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, defineSkill } from "@alvin0/ai-agent-sdk-core/agent"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { Script, answer, batch, call, tool } from "./upgrade-fixture"

function lead(model: Script, extra: object = {}) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  return { registry, lead: defineAgent({
    id: "lead", instructions: "Lead.", provider: "p", model: "gpt-6-luna", compaction: false, ...extra,
  }) }
}

async function inherit(extra: object) {
  const skill = { kind: "skill-provider", id: "s", async list() { return [] }, async load() { throw Error("unused") } }
  try {
    const team = createManagedAgentTeam({
      ...lead(new Script([])),
      workerSessionOptions: { skills: [skill], ...extra },
      leadSessionOptions: { approvals: { async request() { return "allow" } }, tools: [tool()] },
    } as never)
    await team.dispose()
    return "created"
  } catch (error) { return String(error) }
}

function setup(role: object, configured: boolean, last: boolean) {
  const seen: unknown[] = []
  const report = createCodeModeTool({ name: "report", executor: { id: "fixture", async execute(_, bridge) {
    seen.push("report")
    const result = await bridge.call("read", {})
    seen.push(result.ok ? result.value : result.code)
    return { logs: [], result: 1 }
  } } })
  const read = tool(() => { seen.push("read"); return 7 }, "read")
  const model = new Script([batch(call("a", "report", '{"code":"go"}')), answer("done")])
  const team = createManagedAgentTeam({
    ...lead(model, configured ? {
      tools: [read],
      experimentalCodeMode: { toolName: "report", exposure: "both", allow: ["read"],
        provider: { id: "fixture", createTool: () => report } },
    } : {}), roles: [{ name: "reader", description: "r", ...role }],
    workerSessionOptions: configured ? {} : { tools: last ? [read, report] : [report, read],
      experimentalPrograms: [{ tool: "report", allow: ["read"], maxCalls: 5 }] },
  })
  return { team, model, seen }
}

async function grants(role: object, configured = false, last = false) {
  const { team, model, seen } = setup(role, configured, last)
  try {
    await team.spawn({ name: "alpha", task: "x", context: "fresh", role: "reader" })
    await team.awaitWorker("alpha")
    const result = model.requests[1]?.messages.flatMap(m => m.content)
      .find(b => b.type === "tool-result")
    const denial = result?.type === "tool-result" && !seen.length ? result.content : undefined
    return { seen, ...(denial && { denial }), tools: model.requests[0]?.tools?.map(t => t.name) }
  } finally { await team.dispose() }
}

async function withSkill() {
  const model = new Script([])
  const skill = defineSkill({ id: "proofread", name: "Proofread", description: "Check spelling.",
    instructions: "Correct errors." })
  const team = createManagedAgentTeam({
    ...lead(model), leadSessionOptions: { tools: [tool(undefined, "read")] }, workerSessionOptions: { skills: [skill] },
  })
  try {
    await team.spawn({ name: "alpha", task: "x", context: "fresh" })
    await team.awaitWorker("alpha")
    return model.requests[0]?.tools?.map(t => t.name)
  } finally { await team.dispose() }
}

async function sample() {
  return {
    withSkill: await withSkill(), skills: await inherit({}), ownTools: await inherit({ tools: [] }),
    restricted: await grants({ tools: ["report", "read"] }), open: await grants({}),
    managed: await grants({ tools: ["report", "read"] }, true),
    narrowed: await grants({ tools: ["report"] }, true),
    limited: await grants({ tools: ["read", "report"] }, false, true),
    unrestricted: await grants({}, false, true),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("resolves inherited tool guards at creation and limits program grants to unrestricted roles", async () => {
  const data = readFileSync(join(dirname(parity), "managed_role_grants.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(data))
})
