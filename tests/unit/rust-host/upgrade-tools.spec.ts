import { expect, it } from "vitest"
import { batch, call, fixture, report, settle, sleep, tool } from "./upgrade-fixture"

it.each([
  ["return", "counts the dispatched call"],
  ["throw", "reports cancellation even if execution throws"],
  ["cleanup", "waits for cleanup before rejecting"],
  ["ignore", "names the unresponsive tool in the timeout"],
  ["afterToolBatch", "still invokes afterToolBatch"],
])("abort inside a tool (%s) %s", async mode => {
  const control = new AbortController()
  let done = false, hooks = 0
  const t = tool(async () => {
    control.abort()
    if (mode === "throw") throw Error("broken")
    if (mode === "cleanup") await sleep(8)
    if (mode === "ignore") await new Promise(() => {})
    done = true
    return 1
  })
  const f = await fixture({ control, def: { tools: [t] }, replies: [batch()],
    session: { runtimeLimits: { toolTeardownTimeoutMs: 60 },
      ...mode === "afterToolBatch" ? { hooks: { afterToolBatch() { hooks++ } } } : {} } })
  const r = await settle(f.run())
  const result = f.events.find(e => e.type === "tool-result")!
  expect(done).toBe(!["throw", "ignore"].includes(mode))
  expect(hooks).toBe(mode === "afterToolBatch" ? 1 : 0)
  expect(result).toBeDefined()
  expect(result.dispatched).toBeUndefined()
  expect(r.report.operationCounts.tool.error).toBe(1)
  expect(r.report.status).toBe("aborted")
  if (mode === "ignore") {
    const message = 'tool "t" execution ignored cancellation for more than 60ms; ' +
      "the in-process operation may still be running"
    expect(result.result!.error).toEqual({ code: "TOOL_TEARDOWN_TIMEOUT", message })
    expect(r).toMatchObject({ message })
    expect(r.report.errors.map(e => e.code)).toEqual(Array(3).fill("TOOL_TEARDOWN_TIMEOUT"))
    return
  }
  expect(result.result!.error).toEqual({ code: "TOOL_ABORTED", message: "the call was cancelled" })
  if (mode === "afterToolBatch") {
    expect(r).toMatchObject({ message: "model stream was aborted" })
    expect(r.report.operationCounts.hook.aborted).toBe(1)
    expect(r.report.errors).toHaveLength(4)
  } else {
    expect(f.events.find(e => e.type === "turn-end")?.outcome?.toolCalls).toBe(1)
    expect(r.report.errors.map(e => e.code)).toEqual(["TOOL_ABORTED", "OPERATION_FAILED"])
  }
})

it.each([
  ["duplicate", [call(), call()]], ["unknown", [call(), call("b", "unknown")]],
  ["malformed", [call("a", "t", "{")]], ["spent", [call(), call("b")]],
] as const)("reports the dispatched calls and errors for %s calls", async (name, calls) => {
  const ids: string[] = []
  const f = await fixture({ replies: [batch(...calls)], def: { tools: [tool(id => ids.push(id))],
    maxToolCalls: name === "duplicate" ? 4 : 1 } })
  const r = await settle(f.run())
  const malformed = name === "malformed", duplicate = name === "duplicate"
  expect(ids).toEqual(malformed ? [] : ["a"])
  expect(r).toMatchObject({ outcome: { toolCalls: malformed ? 0 : 1 } })
  const counts = duplicate ? "total1,success1" : "total2,success2"
  expect(report(r, "tool")).toBe(malformed
    ? "success MALFORMED_ARGUMENTS tool=total1,error1" : "success tool=" + counts)
  const results = f.events.filter(e => e.type === "tool-result")
  const dispatched = duplicate ? [undefined] : [undefined, false]
  expect(results.map(e => e.dispatched)).toEqual(malformed ? [false] : dispatched)
})

it.each([1, 2])("waits for %i parallel calls before starting an exclusive call", async n => {
  const log: string[] = []
  const run = async (id: string) => {
    log.push(id)
    await sleep(id === "a" ? 12 : 1)
    log.push("done " + id)
    return 1
  }
  const calls = [call(), call("b")].slice(0, n)
  const f = await fixture({ replies: [batch(...calls, call("x", "own"))],
    def: { tools: [tool(run, "t", true), tool(run, "own")] } })
  const r = await f.run()
  expect(log.slice(-2)).toEqual(["x", "done x"])
  expect(log.slice(0, n)).toEqual(calls.map(c => c.id))
  expect(r.report.operationCounts.tool.success).toBe(n + 1)
})
