import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { answer, Script, tool } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"

function conflict(create: () => unknown) {
  try { create() }
  catch (error) {
    if (!(error instanceof Error) || !("code" in error) || !("conflict" in error)) throw error
    return { message: error.message, code: error.code, conflict: error.conflict }
  }
  throw Error("no conflict")
}

async function admission() {
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], defaultModel: { provider: "p", id: "gpt-6-luna" },
    setup(registry) { registry.registerAdapter(new Script([answer("first"), answer("second")])) } })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  const input = { id: "desk", model: { provider: "p", id: "gpt-6-luna" }, instructions: "Answer." }
  try {
    const duplicate = conflict(() => runtime.agent({ ...input, tools: [tool(), tool(undefined, "pen"), tool()] }))
    const reserved = tool(undefined, "load_skill")
    const taken = conflict(() => runtime.agent({ ...input, tools: [reserved], allowedSkillIds: ["draw"] }))
    const calls: string[] = []
    const lifecycleHooks = {
      SessionStart: [{ handler() { calls.push("start") } }],
      SessionEnd: [{ handler() { calls.push("end") } }],
    }
    const agent = runtime.agent({ ...input, tools: [reserved], allowedSkillIds: [], lifecycleHooks })
    const defaults = [runtime.agent({ id: "auto", instructions: "Answer." }).model,
      runtime.agent({ ...input, model: { provider: "p" } }).model]
    const first = await agent.generate("hi")
    const handle = agent.stream("hi")
    for await (const _event of handle) { /* Drain the reader before using result. */ }
    const second = await handle.result
    return { defaults, calls, duplicate, taken, model: agent.model, answers: [first.text, second.text],
      reason: second.stopReason }
  } finally { await runtime.close() }
}

it("binds an agent and reserves active skill controls in the executable namespace", async () => {
  const actual = await admission()
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "runtime_admission.json"), "utf8"))
  expect(actual).toEqual(expected)
})
