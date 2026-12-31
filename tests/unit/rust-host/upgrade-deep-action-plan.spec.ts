// Admission and lookup order from the published 0.1.19 action fusion builder.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineActionFusion } from "@alvin0/ai-agent-sdk-core/tools"

function ordered(names: string[]) {
  let reads = 0
  const steps = names.map(tool => ({ tool, arguments: () => ({}) }))
  try {
    const { grant } = defineActionFusion({
      name: "apply",
      description: "Check the plan",
      parameters: { type: "object" },
      get steps() {
        reads++
        return steps
      },
    })
    return { names, reads, allow: grant.allow, calls: grant.maxCalls }
  } catch (error) {
    return { names, reads, message: (error as Error).message }
  }
}

function sample() {
  const many = Array.from({ length: 64 }, () => "edit")
  return [[], ["edit"], ["test", "edit", "test"], [" "], ["apply"], many, [...many, "test"]].map(ordered)
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("resolves a fusion grant in call order and reads the upper bound separately", () => {
  const fixture: unknown = JSON.parse(readFileSync(join(dirname(parity), "deep_action_plan.json"), "utf8"))
  expect(sample()).toEqual(fixture)
})

it("uses the captured steps after the independent option checks", () => {
  const first = { tool: "first", arguments: () => ({}) }
  const captured = { tool: "captured", arguments: () => ({}) }
  for (const selected of [[], [captured, captured]]) {
    let reads = 0
    const { grant } = defineActionFusion({
      name: "apply",
      description: "Capture once",
      parameters: { type: "object" },
      get steps() {
        reads++
        return reads === 4 ? selected : [first]
      },
    })
    expect([reads, grant.allow, grant.maxCalls]).toEqual([4, selected.length ? ["captured"] : [], selected.length])
  }
})
