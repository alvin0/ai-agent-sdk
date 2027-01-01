import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelRegistry, defineAgent } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { Script, answer, batch, call, tool } from "./upgrade-fixture"

async function observe(managed: boolean, background: boolean) {
  const posts: string[] = []
  const model = new Script([batch(call("a", "report", '{"code":"go"}')), answer("done")])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const report = createCodeModeTool({ name: "report", executor: { id: "fixture", async execute(_, bridge) {
    const value = await bridge.call("read", {})
    if (!value.ok) throw Error(value.code)
    return { logs: [], result: 1 }
  } } })
  const def = { instructions: "Work.", provider: "p", model: "gpt-6-luna", compaction: false as const }
  const lead = defineAgent({ ...def, id: "lead" })
  const workerTemplate = defineAgent({ ...def, id: "worker", tools: [tool(() => 7, "read"), report] })
  const lifecycleHooks = { PostToolUse: [{ async: background, handler({ toolName }: { toolName: string }) {
    posts.push(toolName)
    if (toolName === "read") return { additionalContext: "child-context-468" }
    return {}
  } }] }
  const options = { experimentalPrograms: [{ tool: "report", allow: ["read"], maxCalls: 2 }], lifecycleHooks }
  if (managed) {
    const team = createManagedAgentTeam({ registry, lead, workerTemplate, workerSessionOptions: options })
    try {
      await team.spawn({ name: "alpha", task: "x", context: "fresh" })
      await team.awaitWorker("alpha")
    } finally { await team.dispose() }
  } else {
    const session = workerTemplate.createSession({ registry, ...options })
    try { await session.run("x") } finally { await session.close() }
  }
  const context = model.requests.map(({ system, messages }) =>
    JSON.stringify([system, messages]).split("child-context-468").length - 1)
  return { managed, background, posts, context }
}

async function sample() {
  return [
    await observe(false, false), await observe(true, false),
    await observe(false, true), await observe(true, true),
  ]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("carries additional context from a child PostToolUse hook to the next worker model request", async () => {
  const expected = readFileSync(join(dirname(parity), "child_hook_context.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
