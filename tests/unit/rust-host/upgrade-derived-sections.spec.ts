import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelRegistry, defineContextSection } from "@alvin0/ai-agent-sdk-core"
import { cloneAgent, defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { defineSkill } from "@alvin0/ai-agent-sdk-core/skills"
import { answer, Script, tool } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
async function copies() {
  const trace: string[] = []
  function contents(id: string) {
    return {
      tools: [tool(undefined, id)], skillIds: [id],
      skills: [defineSkill({ id, description: "Apply.", instructions: "Read." })],
      contextSections: [defineContextSection({ id, resolve() {
        trace.push(id)
        return { revision: id, text: id }
      } })],
    }
  }
  const initial = defineAgent({
    id: "desk", instructions: "Think.", provider: "p", model: "gpt-6-luna", ...contents("alpha"),
    compaction: false, inputModalities: ["text"], maxTurns: 4, maxToolCalls: 12,
  })
  const derived = cloneAgent(initial, { id: "peer", ...contents("beta"), inputModalities: ["text","image"],
    maxToolCalls: 2 })
  const empty = derived.with({ tools: [], skills: [], skillIds: [], contextSections: [] })
  const variants = []
  for (const agent of [derived, empty, initial]) {
    const registry = new ModelRegistry()
    const model = new Script([answer()])
    registry.registerAdapter(["p"], model)
    const session = agent.createSession({ registry })
    try {
      await session.run("check")
      const request = model.requests[0]
      if (!request) throw Error("missing model request")
      variants.push({
        id: agent.id, name: agent.name, compact: agent.compaction !== false,
        accepts: request.inputModalities, turns: agent.maxTurns, calls: agent.maxToolCalls,
        tools: request.tools?.map(t => t.name) ?? [], system: request.system,
      })
    } finally { await session.close() }
  }
  const invalid = [
    () => initial.with({ tools: [tool(undefined, "load_skill")], skillIds: [] }),
    () => initial.with({ inputModalities: [] }),
    () => initial.with({ inputModalities: ["image", "image"] }),
  ].map(create => {
    try { create() }
    catch (error) {
      if (!(error instanceof Error)) throw error
      return error.message
    }
    throw Error("invalid copy accepted")
  })
  return { trace, variants, invalid }
}

it("replaces each catalog on a copy and leaves the source usable", async () => {
  const actual = await copies()
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "derived_sections.json"), "utf8"))
  expect(actual).toEqual(expected)
})
