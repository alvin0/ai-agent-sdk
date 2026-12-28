import { expect, it } from "vitest"
import { answer, batch, fixture, memory, settle, skills, type Observation } from "./upgrade-fixture"

// Match each end to its own start even where afterToolBatch overlaps the tool.
function trace(records: Observation[]) {
  const names = new Map<string, string>()
  const spans = records.filter(e => e.name !== "sdk.log")
  const root = spans[0]?.correlation.spanId
  const sequence = spans.map(({ name, phase, correlation: c, data }) => {
    if (c.spanId !== root) expect(c.parentSpanId).toBe(root)
    if (phase === "start") {
      expect(names.has(c.spanId)).toBe(false)
      names.set(c.spanId, name)
      return data?.hook ?? data?.operation ?? data?.name ?? name
    }
    expect(phase).toBe("end")
    expect(names.get(c.spanId)).toBe(name)
    names.delete(c.spanId)
    return name + "/" + String(data?.status)
  })
  expect(names.size).toBe(0)
  return sequence
}

const skill = ["sdk.skill.operation", "sdk.skill.operation/success"]
const mem = ["sdk.memory.operation", "sdk.memory.operation/success"]
const model = ["stream", "sdk.model.call/success"]
const hookEnd = "sdk.hook.call/success"
const step = ["beforeStep", ...mem, hookEnd, ...model]

it.each(["ok", "throw", "open"])("exports paired lifecycle spans for %s", async mode => {
  const handler = () => {
    if (mode === "throw") throw Error("broken")
    return mode === "open" ? { continue: false, stopReason: "halt" } : undefined
  }
  const f = await fixture({ runtime: true, replies: [batch()],
    session: { lifecycleHooks: { PreToolUse: [{ handler }] } } })
  await settle(f.run())
  await f.session.close()
  const failed = mode === "throw"
  const end = mode === "open" ? ["sdk.agent.turn/error", "sdk.tool.call/unknown", "sdk.agent.run/unknown"]
    : ["afterToolBatch", "sdk.tool.call/success", hookEnd, ...step, "beforeCompletion", hookEnd,
      "onTurnEnd", hookEnd, "sdk.agent.turn/success", "sdk.agent.run/success"]
  expect(trace(f.records)).toEqual(["sdk.agent.run", ...skill, ...mem, "sdk.agent.turn", ...step,
    "execute_tool t", "PreToolUse#0", failed ? "sdk.hook.call/error" : hookEnd, ...end])
  expect(f.records.filter(e => e.data?.message === "Lifecycle hook failed")).toHaveLength(failed ? 1 : 0)
})

it("exports a refused admission without turn spans", async () => {
  const f = await fixture({ runtime: true, def: { skills: skills() } })
  await settle(f.run())
  await f.session.close()
  expect(trace(f.records)).toEqual(["sdk.agent.run", "sdk.skill.operation", "sdk.skill.operation/error",
    "sdk.agent.run/error"])
})

it.each(["load", "commit", "ok"])("exports memory operations in turn order for %s", async mode => {
  const f = await fixture({ runtime: true, session: { memory: memory(mode) } })
  await settle(f.run())
  await f.session.close()
  const failure = ["sdk.memory.operation", "sdk.memory.operation/error", "sdk.agent.run/error"]
  const ending = mode === "ok" ? [...mem, "sdk.agent.run/success"] : failure
  const turn = [...mem, ...skill, ...mem, "sdk.agent.turn", ...step, "sdk.agent.turn/success", ...ending]
  expect(trace(f.records)).toEqual(["sdk.agent.run", ...mode === "load" ? failure : turn])
  const logs = f.records.map(e => e.data?.message).filter(s => s?.startsWith("Memory "))
  expect(logs).toEqual(mode === "load" ? ["Memory load started", "Memory load failed"]
    : ["Memory load started", "Memory load completed", "Memory commit started",
      mode === "ok" ? "Memory commit completed" : "Memory commit failed"])
})

it("exports manual compaction and confirms delivery in the report", async () => {
  const long = "one two three four five six seven eight nine ten ".repeat(60)
  const f = await fixture({ runtime: true, replies: [answer(long), answer(long), answer(long), answer("short summary")],
    def: { compaction: { maxInputTokens: 100000 }, lifecycleHooks: { PreCompact: [{ handler() {} }] } } })
  for (let i = 0; i < 3; i++) await f.run(long)
  const result = await f.session.compact()
  await f.session.close()
  expect(result).toMatchObject({ summary: "short summary", trigger: "manual",
    report: { status: "success", delivery: { mode: "operational", complete: true,
      acceptedCritical: 11, rejectedCritical: 0, pendingCritical: 0 } } })
  const last = f.records.findLastIndex(e => e.name === "sdk.agent.run" && e.phase === "start")
  expect(trace(f.records.slice(last))).toEqual(["sdk.agent.run", ...skill, "sdk.compaction",
    "PreCompact#0", hookEnd, ...model, "sdk.compaction/success", "sdk.agent.run/success"])
})
