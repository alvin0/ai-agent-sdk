import { expect, it } from "vitest"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call, fixture, report, settle, sleep, tool } from "./upgrade-fixture"

it.each([
  ["one", "one child returns", "success tool=total2,success2"],
  ["two", "two children return", "success tool=total3,success3"],
  ["throw", "the child throws", "success TOOL_FAILED tool=total2,success1,error1"],
  ["approval", "approval throws",
    "error OPERATION_FAILED TOOL_FAILED TOOL_FAILED TOOL_FAILED TOOL_FAILED tool=total2,error2"],
  ["abort", "the child aborts the run",
    "aborted TOOL_ABORTED TOOL_ABORTED OPERATION_FAILED tool=total2,error1,aborted1"],
  ["left", "the program exits before the child",
    "success TOOL_ABORTED tool=total2,success1,aborted1"],
  ["ignore", "the child ignores cancellation",
    "unknown TOOL_TEARDOWN_TIMEOUT TOOL_TEARDOWN_TIMEOUT TOOL_TEARDOWN_TIMEOUT " +
    "OPERATION_TERMINAL_MISSING tool=total2,error1,unknown1"],
])(
  "%s counts nested calls when %s", async (mode, _, expected) => {
    const control = new AbortController()
    const calls: string[] = []
    let started!: () => void
    const ready = new Promise<void>(resolve => { started = resolve })
    const child = tool(async () => {
      calls.push("start")
      started()
      if (mode === "abort") control.abort()
      if (mode === "throw") throw Error("kid")
      if (mode === "left") await sleep(15)
      if (mode === "ignore") await new Promise(() => {})
      calls.push("end")
      return 7
    }, "child")
    const program = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
      const result = bridge.call("child", {})
      if (mode === "left" || mode === "ignore") {
        void result.catch(() => {})
        await ready
        return { logs: [], result: 1 }
      }
      await result
      return { logs: [], result: mode === "two" ? await bridge.call("child", {}) : 1 }
    } } })
    const approval = { interceptors: [{ name: "i", before: (c: { toolName: string }) =>
      ({ kind: c.toolName === "child" ? "ask" : "allow", reason: "check" }) }],
    approvals: { async request() { throw Error("approval") } } }
    const f = await fixture({ control, runtime: ["one", "two", "throw"].includes(mode),
      replies: [batch(call("a", program.name, '{"code":"return 1"}'))], def: { tools: [child, program] },
      session: { runtimeLimits: { toolTeardownTimeoutMs: 60 },
        experimentalPrograms: [{ tool: program.name, allow: ["child"], maxCalls: 4 }],
        ...mode === "approval" ? approval : {} } })
    const r = await settle(f.run())
    await f.session.close()
    expect(report(r, "tool")).toBe(expected)
    if (mode === "approval") {
      expect(calls).toEqual([])
      expect(r).toMatchObject({ message: "approval" })
    }
    if (mode === "left") {
      expect(calls).toEqual(["start", "end"])
      expect(r).toMatchObject({ outcome: { toolCalls: 2 } })
    }
    if (mode === "ignore") expect(r).toMatchObject({
      message: 'tool "run_code" nested call ignored cancellation for more than 60ms; ' +
        "the in-process operation may still be running",
    })
    if (["one", "two", "throw"].includes(mode)) {
      const spans = f.records.filter(e => e.name === "sdk.tool.call")
      expect(spans.map(e => e.data?.name ?? e.data?.status)).toEqual([
        "execute_tool run_code", "execute_tool child", mode === "throw" ? "error" : "success",
        ...mode === "two" ? ["execute_tool child", "success"] : [], "success",
      ])
    }
  })

it.each(["text", "throw", "empty"])("counts the %s program context as a hook", async mode => {
  const program = defineTool({ name: "prog", description: "program", parameters: { type: "object" },
    execute: () => 1, experimentalProgramContext() {
      if (mode === "throw") throw Error("render")
      return mode === "text" ? "context of prog" : ""
    } })
  const f = await fixture({ def: { tools: [tool(), program] },
    session: { experimentalPrograms: [{ tool: program.name, allow: ["t"], maxCalls: 1 }] } })
  const r = await settle(f.run())
  expect(report(r, "hook")).toBe(mode === "throw"
    ? "success OPERATION_FAILED hook=total2,success1,error1" : "success hook=total2,success2")
  expect(JSON.stringify(f.model.requests).includes("context of prog")).toBe(mode === "text")
})
