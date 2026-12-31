import { expect, it } from "vitest"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { answer, batch, call, fixture, sleep, tool } from "./upgrade-fixture"

type Measurement = { toolName: string, durationMs: number, hookEventName: string }

function handler(trace: string[], times: number[]) {
  return (input: Measurement) => {
    trace.push([input.hookEventName, input.toolName].join(" "))
    times.push(input.durationMs)
  }
}

for (const kind of ["success", "failure", "program"]) {
  it("excludes slow result policies from the duration of " + kind, async () => {
    const trace: string[] = []
    const times: number[] = []
    const failed = kind === "failure"
    const child = tool(() => {
      if (failed) throw new Error("broken")
      return 1
    })
    const parent = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
      await bridge.call("t", {})
      return { logs: [], result: "done" }
    } } })
    const program = kind === "program"
    const hooks = [{ handler: handler(trace, times) }]
    const lifecycleHooks = { PostToolUse: hooks, PostToolUseFailure: hooks }
    const f = await fixture({
      def: { tools: program ? [child, parent] : [child] },
      replies: [program ? batch(call("a", parent.name, '{"code":"go"}')) : batch(), answer()],
      session: {
        lifecycleHooks,
        ...(program && { experimentalPrograms: [{ tool: parent.name, allow: ["t"], maxCalls: 1 }] }),
        interceptors: [{ name: "pause", async after({ toolName }: Measurement) {
          trace.push("after " + toolName)
          await sleep(300)
          return { kind: "accept" }
        } }],
      },
    })
    await f.run()
    const expected = ["after t", failed ? "PostToolUseFailure t" : "PostToolUse t"]
    if (program) expected.push("after run_code", "PostToolUse run_code")
    expect(trace).toEqual(expected)
    expect(times[0]).toBeGreaterThanOrEqual(0)
    expect(times[0]).toBeLessThan(100)
    if (program) {
      expect(times[1]).toBeGreaterThanOrEqual(280)
      expect(times[1]).toBeLessThan(550)
    }
  })
}
