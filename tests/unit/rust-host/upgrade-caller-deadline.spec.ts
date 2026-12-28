import { expect, it } from "vitest"
import { defineTool, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { direct, entries } from "./upgrade-direct-fixture"
import { batch } from "./upgrade-fixture"

it("retains the timeout reason of the pipeline or the tool that expired first", async () => {
  const rows = []
  for (const entry of entries) {
    for (const body of [false, true]) {
      const { run } = direct(entry, [batch()])
      const tools = new ToolRegistry()
      tools.register(defineTool({ name: "t", description: "t", parameters: { type: "object" },
        ...(body ? { timeoutMs: 10 } : {}), execute: () => new Promise<string>(() => {}) }))
      try {
        await run({ tools, bounds: { maxToolDurationMs: body ? 1000 : 10, toolTeardownTimeoutMs: 5 } })
      } catch (error) {
        const { code, cause } = error as { code: string; cause: Error }
        rows.push([entry, code, cause?.name, cause?.message])
      }
    }
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "runTurn",
        "TOOL_TEARDOWN_TIMEOUT",
        "TimeoutError",
        "The operation was aborted due to timeout",
      ],
      [
        "runTurn",
        "TOOL_TEARDOWN_TIMEOUT",
        "Error",
        "tool timed out after 10ms",
      ],
      [
        "runAgent",
        "TOOL_TEARDOWN_TIMEOUT",
        "TimeoutError",
        "The operation was aborted due to timeout",
      ],
      [
        "runAgent",
        "TOOL_TEARDOWN_TIMEOUT",
        "Error",
        "tool timed out after 10ms",
      ],
    ]
  `)
})
