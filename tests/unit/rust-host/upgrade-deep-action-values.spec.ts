// 0.1.19 retains JavaScript code units even when a tool name or diagnostic ends mid-pair.
import { expect, it } from "vitest"
import { defineActionFusion } from "../../../packages/core/src/agent/tool/index.ts"
import { attachNestedToolPort, bindNestedToolPort } from "../../../packages/core/src/agent/tool/nested.ts"

async function failure(tool: string) {
  const plan = defineActionFusion({
    name: "apply", description: "See failure", parameters: { type: "object" },
    steps: [{ tool, arguments: () => ({}) }],
  })
  const call = {}
  const seen: string[] = []
  const context = { signal: new AbortController().signal } as Parameters<typeof bindNestedToolPort>[1]
  attachNestedToolPort(call, {
    catalog: () => [],
    release: () => false,
    load() { throw Error("unused") },
    async call(name) {
      seen.push(name)
      return { ok: false, code: "cut\ud83d", message: "error\ud83d" }
    },
  })
  bindNestedToolPort(call, context)
  const report = await plan.tool.execute({}, context)
  return { allow: plan.grant.allow, seen, report }
}

for (const tool of ["edit", "edit\ud83d"]) {
  it("preserves the name and the failure text of the child " + JSON.stringify(tool), async () => {
    expect(await failure(tool)).toEqual({
      allow: [tool], seen: [tool],
      report: { ok: false, completedSteps: 0, results: [], failedTool: tool,
        error: { code: "cut\ud83d", message: "error\ud83d" } },
    })
  })
}
