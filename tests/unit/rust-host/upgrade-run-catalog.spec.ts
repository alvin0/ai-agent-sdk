import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createManagedAgentTeam, defineSkill } from "@alvin0/ai-agent-sdk-core/agent"
import { createAgentRuntime, defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { defineToolSource } from "@alvin0/ai-agent-sdk-core/tools"
import { answer, batch, call, Script, tool } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"

async function leadTools(progressiveToolDisclosure: boolean) {
  const model = new Script([answer()])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const skill = defineSkill({ id: "edit", name: "Edit", description: "Edit text", instructions: "Check." })
  const lead = defineAgent({ id: "lead", instructions: "Lead.", provider: "p", model: "gpt-6-luna",
    tools: [tool(undefined, "read")], skills: [skill] })
  const team = createManagedAgentTeam({ registry, lead, progressiveToolDisclosure })
  try {
    await team.run("hi")
    return model.requests[0]?.tools?.map(t => t.name)
  } finally { await team.dispose() }
}

async function refused(invoke: () => Promise<unknown>) {
  try {
    await invoke()
  } catch (error) {
    if (error instanceof Error && "code" in error) return [error.code, error.message]
    throw error
  }
  throw new Error("Expected the invalid catalog to be refused")
}

async function observe() {
  const calls: string[] = []
  let revision = "r1"
  const remote = defineToolSource({ id: "remote", snapshot({ signal, logger }) {
    const pinned = revision
    calls.push([pinned, signal.aborted, Boolean(logger)].join("/"))
    return { revision: pinned, tools: [tool(() => calls.push(pinned), "update")] }
  } })
  const local = defineToolSource({ id: "session", snapshot() {
    calls.push("local")
    return { revision: "current", tools: [tool(undefined, "read")] }
  } })
  const model = new Script([() => { revision = "changed"; return batch(call("a", "update")) }, answer(),
    batch(call("b", "update")), answer()])
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], defaultModel: { provider: "p", id: "gpt-6-luna" },
    setup(registry) { registry.registerAdapter(model) } })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  try {
    const agent = runtime.agent({ id: "desk", instructions: "Use the tools.", toolSources: [remote] })
    const session = agent.createSession({ toolSources: [local] })
    const first = await session.run("a")
    revision = "r2"
    const second = await session.run("b")
    await session.close()
    const probe = async (source: typeof remote) => {
      const probeSession = agent.createSession({ toolSources: [source] })
      try { await probeSession.run("probe") } finally { await probeSession.close() }
    }
    const before = calls.slice()
    const failures = [
      await refused(() => probe(remote)),
      await refused(() => probe(defineToolSource({ id: "bad", snapshot() { throw new Error("source failed") } }))),
      await refused(() => probe(defineToolSource({ id: "bad", snapshot: () => ({ revision: "", tools: [] }) }))),
      await refused(() => probe(defineToolSource({ id: "bad", snapshot: () => ({
        revision: "next", tools: [tool(undefined, "update")],
      }) }))),
    ]
    return { calls: before, failures, requests: model.requests.map(r => r.tools?.map(t => t.name)),
      identity: [remote.kind, remote.apiVersion, remote.id],
      references: [first, second].map(r => r.report.toolSourceSnapshots) }
  } finally { await runtime.close() }
}

it("pins each tool source once per invocation and reports only the source and revision", async () => {
  const actual = { ...await observe(), leads: [await leadTools(true), await leadTools(false)] }
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "run_catalog.json"), "utf8"))
  expect(actual).toEqual(expected)
})
