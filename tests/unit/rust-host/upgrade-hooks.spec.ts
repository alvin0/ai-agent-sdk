import { expect, it } from "vitest"
import { batch, fail, fixture, rejected, report, settle } from "./upgrade-fixture"

it.each([
  ["beforeStep", 1], ["checkpoint", 3], ["afterToolBatch", 2], ["beforeCompletion", 3],
  ["onTurnEnd", 3], ["onRequestError", 2],
] as const)("reports one failed %s operation and the failed turn", async (name, total) => {
  const f = await fixture({ replies: [name === "onRequestError" ? fail() : batch()],
    session: { hooks: { [name]() { throw Error("broken") } } } })
  const r = await settle(f.run())
  const prefix = name === "onRequestError" ? "USAGE_MISSING SERVER " : ""
  const codes = name === "checkpoint" ? "OPERATION_FAILED CHECKPOINT_FAILED"
    : "OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED"
  expect(report(r)).toBe("error " + prefix + codes)
  expect(r.report.operationCounts.hook).toMatchObject({ total, error: 1, success: total - 1 })
  expect(r.report.operationCounts.turn.error).toBe(1)
})

it.each(["beforeStep", "afterToolBatch", "beforeCompletion", "onTurnEnd"])(
  "abort during %s rejects with the stream abort cause", async name => {
    const control = new AbortController()
    const f = await fixture({ control, replies: [batch()],
      session: { hooks: { [name]() { control.abort(Error("stop")) } } } })
    const r = await rejected(f.run())
    expect(r.message).toBe("model stream was aborted")
    expect(r.cause).toMatchObject({ name: "StreamAbortError", message: r.message })
    expect(r.report.operationCounts.hook.aborted).toBe(1)
    expect(report(r)).toBe("aborted OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED")
  })

it.each(["retry", "fail"])("passes a rejected step to onRequestError for %s", async action => {
  let attempts = 0
  const errors: string[] = []
  const f = await fixture({ session: { hooks: {
    beforeStep: () => attempts++ ? { kind: "proceed" } : { kind: "reject", reason: "halt" },
    onRequestError({ failure }: { failure: { code: string } }) {
      errors.push(failure.code)
      return action
    },
  } } })
  const r = await f.run()
  const retry = action === "retry"
  expect(errors).toEqual(["STEP_REJECTED"])
  expect(attempts).toBe(retry ? 2 : 1)
  expect(r.text).toBe(retry ? "ok" : "")
  expect(report(r, "hook")).toBe(retry ? "success hook=total3,success3" : "error STEP_REJECTED hook=total2,success2")
})

it.each(["hang", "throw", "ok"])("counts a context section as a hook for %s", async mode => {
  const f = await fixture({ runtime: true, session: { runtimeLimits: { hookTimeoutMs: 40, hookTeardownTimeoutMs: 40 },
    contextSections: [{ id: "mine", resolve() {
      if (mode === "hang") return new Promise(() => {})
      if (mode === "throw") throw Error("section")
      return { revision: "1", text: "hello" }
    } }] } })
  const r = await f.run()
  await f.session.close()
  const error = mode === "hang" ? "HOOK_TEARDOWN_TIMEOUT" : "OPERATION_FAILED"
  expect(report(r, "hook")).toBe(mode === "ok" ? "success hook=total2,success2"
    : "success " + error + " hook=total2,success1,error1")
  const logs = f.records.filter(e => e.data?.message?.includes("section"))
  expect(logs.map(e => e.data?.message)).toEqual(mode === "ok" ? [] : ["context section resolve failed"])
  expect(f.model.requests).toHaveLength(1)
})

it.each([
  ["Stop", 2, "error", 3], ["PreToolUse", 1, "unknown", 3], ["PostToolUse", 1, "error", 4],
  ["UserPromptSubmit", 0, "error", 1], ["StopFailure", 1, "error", 4],
] as const)("%s can stop a run and preserve earlier failures", async (name, requests, status, rows) => {
  const prompt = name === "UserPromptSubmit"
  const handler = () => prompt ? { decision: "block", reason: "no", systemMessage: "note" }
    : { continue: false, stopReason: "halt" }
  const f = await fixture({ replies: [name === "StopFailure" ? fail() : batch()],
    session: { lifecycleHooks: { [name]: [{ handler }] } } })
  const error = await rejected(f.run())
  expect(error.message).toBe(prompt ? "no" : "halt")
  expect(f.model.requests).toHaveLength(requests)
  const codes = Array<string>(rows).fill("LIFECYCLE_HOOK_STOP")
  if (name === "PreToolUse") codes[2] = "OPERATION_TERMINAL_MISSING"
  if (name === "StopFailure") codes.splice(0, 3, "USAGE_MISSING", "SERVER", "SERVER")
  expect(error.report.status).toBe(status)
  expect(error.report.errors.map(e => e.code)).toEqual(codes)
  if (prompt) expect(f.types()).toBe("hook-system-message")
})

it.each(["SessionStart", "UserPromptSubmit"])("publishes the %s system message in order", async name => {
  const background = name === "UserPromptSubmit"
  const handler = () => ({ systemMessage: "note", ...background ? { decision: "block", reason: "late" } : {} })
  const f = await fixture({ replies: [batch()],
    session: { lifecycleHooks: { [name]: [{ handler, async: background }] } } })
  const r = await f.run()
  expect(report(r, "hook")).toBe("success hook=total6,success6")
  const events = f.events.map(e => e.type).filter(t => /hook|agent|tool/.test(t))
  const start = ["hook-system-message", "agent-start"]
  expect(events).toEqual([...(background ? start.reverse() : start), "tool-call", "tool-result", "agent-end"])
})

it.each(["Stop", "UserPromptSubmit"])("abort releases a pending %s handler", async name => {
  const control = new AbortController()
  const handler = () => {
    setTimeout(() => control.abort(Error("stop")), 5)
    return new Promise(() => {})
  }
  const f = await fixture({ control, session: { lifecycleHooks: { [name]: [{ handler, timeoutMs: 5000 }] } } })
  const r = await rejected(f.run())
  expect(r.message).toBe(name === "Stop" ? "model stream was aborted" : "stop")
  expect(r.report.operationCounts.hook.aborted).toBe(name === "Stop" ? 2 : 1)
}, 1500)
