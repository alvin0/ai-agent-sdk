import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  CONTEXT_SECTION_ID_PATTERN, CONTEXT_SECTION_INVALID, MAX_CONTEXT_SECTION_TEXT_BYTES,
  createAgentRuntime, defineContextSection,
} from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { Script } from "./upgrade-fixture"

const overlay = "  HOST OVERLAY\nKeep bytes!  "
async function sample() {
  const model = new Script([])
  const provider = defineModelProviderPlugin({ id: "p", family: "p", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(model) } })
  const trace: unknown[] = []
  const section = (id: string, text: string) => defineContextSection({ id, resolve(input) {
    trace.push([id, text, input.scope.agentId, input.scope.conversationId, input.step, input.signal.aborted])
    return { revision: "one", text }
  } })
  const runtime = await createAgentRuntime({ providers: [provider] })
  try {
    const agent = runtime.agent({ id: "a", instructions: "Focus.", model: { provider: "p", id: "gpt-6-luna" },
      contextSections: [section("a", "alpha"), section("b", "before")] })
    const session = agent.createSession({ conversationId: "one",
      contextSections: [section("c", "last"), section("b", "after")] })
    const invalid = []
    for (const text of ["  ", "👍".repeat(16385)]) {
      try { await session.run("invalid", { additionalInstructions: text }) }
      catch (error) {
        if (!(error instanceof Error)) throw error
        invalid.push([Reflect.get(error, "code"), error.message])
      }
    }
    await session.run("go", { additionalInstructions: overlay })
    const saved = JSON.stringify(session.snapshot()).includes("HOST OVERLAY")
    await session.run("next")
    await session.close()
    const peer = agent.createSession({ conversationId: "two" })
    await peer.run("go")
    await peer.close()
    return {
      trace, invalid, saved, systems: model.requests.map(r => r.system),
      pattern: CONTEXT_SECTION_ID_PATTERN.source, code: CONTEXT_SECTION_INVALID, limit: MAX_CONTEXT_SECTION_TEXT_BYTES,
    }
  } finally { await runtime.close() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("merges definition sections by id and applies exact additional instructions to one run", async () => {
  const actual = await sample()
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "context_defaults.json"), "utf8"))
  expect(actual).toEqual(expected)
})
