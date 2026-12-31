import { defineSkill } from "@alvin0/ai-agent-sdk-core/agent"
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { answer, batch, call, fixture } from "./upgrade-fixture"

async function exercise() {
  const skill = defineSkill({ id: "proofread", name: "Proofread", description: "Check spelling.",
    instructions: "Correct errors." })
  const inputs: unknown[] = []
  const handler = ({ source, id, loadReason }: { source: string, id?: string, loadReason: string }) => {
    inputs.push({ source, id: id ?? null, loadReason })
  }
  const lifecycleHooks = { InstructionsLoaded: [{ handler }] }
  const load = (id: string) => batch(call(id, "load_skill", JSON.stringify({ skillId: skill.id })))
  const f = await fixture({ def: { skills: [skill], tools: [] },
    session: { lifecycleHooks }, replies: [load("first"), load("again"), answer()] })
  await f.run()
  return inputs
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "hook_skill.json"), "utf8"))
it("keeps both the source and the id of a skill and reports its activation once", async () => {
  expect(await exercise()).toEqual(expected)
})
