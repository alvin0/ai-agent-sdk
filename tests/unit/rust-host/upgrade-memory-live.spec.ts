import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { it, expect, onTestFinished } from "vitest"
import { createTextMessage, defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentMemory, MEMORY_ERROR_CODES, resolveMemoryConfig } from "@alvin0/ai-agent-sdk-core/memory"
import { Script } from "./upgrade-fixture"

const seed = { id: "memory-7", kind: "constraint" as const, content: "  keep dates  " }
function view(memory: AgentMemory) {
  const { version, explicitOriginalObjective, items } = memory.snapshot()
  return { version, explicit: explicitOriginalObjective === true, items: items.map(({ id, kind, content }) =>
    [id, kind, content]) }
}

async function sample() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const agent = defineAgent({ id: "notes", provider: "p", model: "test", instructions: "Focus." })
  const earlier = { ...seed, content: "before" }
  expect(() => resolveMemoryConfig({ seed: [earlier, seed] })).toThrow("duplicate agent memory seed id 'memory-7'")
  const memory = new AgentMemory([earlier, seed])
  const first = agent.createSession({ registry, memory })
  const second = agent.createSession({ registry, memory })
  onTestFinished(async () => { await first.close(); await second.close() })
  const old = createTextMessage("draft")
  first.memory.captureOriginalObjective(old)
  second.memory.rewriteCapturedObjective([old], createTextMessage("edited"))
  const edit = view(memory)
  const saved = first.memory.snapshot()
  const copy = AgentMemory.fromSnapshot(saved)
  const third = agent.createSession({ registry, memory: saved })
  onTestFinished(() => third.close())
  copy.remember({ kind: "decision", content: "archive" })
  second.memory.remember({ id: "original-objective", kind: "objective", content: "explicit" })
  const kept = AgentMemory.fromSnapshot(memory.snapshot())
  kept.rewriteCapturedObjective([createTextMessage("explicit")], createTextMessage("ignored"))
  await first.reset()
  second.memory.forget(seed.id)
  return { edit, copy: view(copy), kept: view(kept), reset: view(first.memory), live: view(memory),
    restored: view(third.memory), codes: MEMORY_ERROR_CODES }
}

it("shares task memory until reset and restores detached snapshots with their objective marker", async () => {
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  const actual = await sample()
  expect(actual).toEqual(JSON.parse(readFileSync(join(dirname(parity), "memory_live.json"), "utf8")))
})
