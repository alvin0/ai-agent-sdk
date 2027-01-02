import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, Script, tool } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const config = { id: "Desk_1-a", instructions: "Explain.", provider: "p", model: "gpt-6-luna" }

function invalid(operation: () => unknown) {
  try {
    operation()
    throw Error("accepted invalid configuration")
  } catch (error) {
    if (!(error instanceof Error) || error.message === "accepted invalid configuration") throw error
    return error.message
  }
}

async function admission() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([answer("ok")]))
  const agent = defineAgent({ ...config, tools: [tool()], maxTokens: 512, effort: "high" })
  const errors = [
    ...[{ id: "9desk" }, { id: "desk.a" }, { instructions: " " }, { instructions: "" }, { name: " " },
      { description: "  " }, { provider: " " }, { model: " " }, { effort: " " },
      { maxTurns: 0 }, { maxToolCalls: 0 }, { maxTokens: 0 }, { contextWindow: 0 }, { tools: [tool(), tool()] }]
      .map(item => invalid(() => defineAgent({ ...config, ...item }))),
    ...[" ", "😃".repeat(129)].map(conversationId => invalid(() => agent.createSession({ registry, conversationId }))),
  ]
  const session = agent.createSession({ registry, conversationId: " desk A " })
  try {
    const { provider, model, reasoningEffort, maxTokens } = session.callConfig({ maxTokens: 128 })
    const identity = session.conversationId
    const system = session.systemInstructions("Current context")
    const snapshot = session.snapshot()
    const restored = agent.resumeSession({ snapshot, registry })
    try {
      await session.reset()
      return {
        errors, identity, system, restored: restored.conversationId, rotated: session.conversationId !== identity,
        call: { provider, model, reasoningEffort, maxTokens },
      }
    } finally { await restored.close() }
  } finally { await session.close() }
}

it("checks agent identities, session identifiers and effective settings", async () => {
  const actual = await admission()
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "agent_admission.json"), "utf8"))
  expect(actual).toEqual(expected)
})
