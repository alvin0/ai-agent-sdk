import { expect, it } from "vitest"
import { ToolError } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call, fixture, report, settle, sleep, tool } from "./upgrade-fixture"
import { direct, listen } from "./upgrade-direct-fixture"

interface Ctx { callId: string; signal: AbortSignal }
type Next = () => Promise<unknown>
type Act = (at: string, signal?: AbortSignal) => unknown

/** Log each callback around a tool. The log of a call shows whether its signal had fired. */
function audit(log: string[], act: Act = () => {}, name = "") {
  const at = (what: string, c: Ctx) => name + what + " " + c.callId + (c.signal.aborted ? " cut" : "")
  return {
    name: "audit" + name,
    async before(c: Ctx, next: Next) {
      log.push(at("before", c))
      await act(name + "before " + c.callId, c.signal)
      const verdict = await next()
      log.push(at("verdict", c) + " " + JSON.stringify(verdict))
      return verdict
    },
    async around(c: Ctx, next: Next) {
      log.push(at("around", c))
      const result = await next()
      log.push(at("back", c))
      return result
    },
    async after(c: Ctx, result: { error?: { code: string } }, next: Next) {
      log.push(at("after", c) + " " + (result.error?.code ?? "ok"))
      await act(name + "after " + c.callId, c.signal)
      return next()
    },
  }
}

const pair = batch(call("a"), call("b"))
const results = (events: { type: string; call?: { callId: string }; result?: { error?: { code: string } } }[]) =>
  events.filter(e => e.type === "tool-result").map(e => e.call?.callId + " " + (e.result?.error?.code ?? "ok"))
const until = (signal: AbortSignal | undefined) => new Promise<void>(resolve => {
  if (signal === undefined || signal.aborted) resolve()
  else signal.addEventListener("abort", () => { resolve() })
})

it.each([true, false])("reviews and renders each started call of an aborted batch (parallel %s)", async safe => {
  const log: string[] = [], control = new AbortController(), rendered: string[] = []
  const run = tool(async id => { log.push("body " + id); await sleep(2); if (id === "a") control.abort(); await sleep(1); return 1 },
    "t", safe)
  const f = await fixture({ control, replies: [pair], def: { tools: [run] }, session: {
    interceptors: [audit(log)], toolErrorRendering(e: { code: string }) { rendered.push(e.code); return "R " + e.code } } })
  const failure = await settle(f.run())
  const own = (id: string) => log.filter(line => line.includes(" " + id))
  expect(own("a").slice(-2)).toEqual(["back a cut", "after a cut TOOL_ABORTED"])
  expect(own("b").slice(-2)).toEqual(safe ? ["back b cut", "after b cut TOOL_ABORTED"] : [])
  expect(results(f.events)).toEqual(["a TOOL_ABORTED", "b TOOL_ABORTED"])
  expect(rendered).toHaveLength(2)
  expect(report(failure as never)).toMatch(/^aborted/)
})

it("ends the siblings of a fatal error with a review and a result", async () => {
  const log: string[] = []
  const run = tool(async id => { if (id === "a") throw ToolError.fatal("stop", "FATAL"); await sleep(3); return 1 }, "t", true)
  const f = await fixture({ replies: [pair], def: { tools: [run] }, session: { interceptors: [audit(log)] } })
  expect(await settle(f.run())).toMatchObject({ code: "FATAL", message: "stop" })
  expect(log.filter(line => line.startsWith("after"))).toEqual(["after b cut TOOL_ABORTED"])
  expect(results(f.events)).toEqual(["a FATAL", "b TOOL_ABORTED"])
})

it.each([["body", "execution"], ["before", "authorization"], ["after", "finalization"]])(
  "names the stage of a %s that ignores an abort", async (deaf, stage) => {
    const control = new AbortController()
    const hold = async (at: string) => { if (at === deaf) { control.abort(); await sleep(60) } }
    const act: Act = at => hold(at.split(" ")[0]!)
    const run = tool(async () => { await hold("body"); return 1 })
    const f = await fixture({ control, replies: [batch()], def: { tools: [run] }, session: {
      interceptors: [audit([], act)], runtimeLimits: { toolTeardownTimeoutMs: 10 } } })
    const failure = await settle(f.run()) as Error
    expect(failure.message).toContain('tool "t" ' + stage + " ignored cancellation for more than 10ms")
  })

it("starts a parallel body while a sibling still waits for its approval", async () => {
  const log: string[] = []
  const run = tool(id => { log.push("body " + id); return 1 }, "t", true)
  const f = await fixture({ replies: [pair], def: { tools: [run] }, session: {
    interceptors: [audit(log, at => at === "before b" ? sleep(8) : undefined)] } })
  await f.run()
  expect(log.indexOf("body a")).toBeLessThan(log.findIndex(line => line.startsWith("verdict b")))
})

it("publishes the result of a fast call before a slower sibling ends", async () => {
  const log: string[] = []
  const run = tool(async id => { if (id === "b") { await sleep(15); log.push("slow end") } return 1 }, "t", true)
  const f = await fixture({ replies: [pair], def: { tools: [run] },
    event(e) { if (e.type === "tool-result") log.push("result") } })
  await f.run()
  expect(log).toEqual(["result", "slow end", "result"])
})

it("lets an around callback call the body again or after it answered", async () => {
  const log: string[] = []
  let late: Next | undefined
  const around = async (_: Ctx, next: Next) => { await next(); late = next; return next() }
  const run = tool(() => log.push("body"))
  const f = await fixture({ replies: [batch()], def: { tools: [run] }, session: { interceptors: [{ name: "i", around }] } })
  await f.run()
  expect(log).toEqual(["body", "body"])
  await late?.()
  expect(log).toHaveLength(3)
})

it.each(["runTurn", "session"])("reviews a call whose time limit passed (%s)", async entry => {
  const log: string[] = []
  const run = tool(async id => { if (id === "a") await sleep(30); return 1 }, "slow")
  const replies = [batch(call("a", "slow"))]
  const interceptors = [audit(log)]
  let events
  if (entry === "session") {
    const f = await fixture({ replies, def: { tools: [run] }, session: {
      interceptors, runtimeLimits: { maxToolDurationMs: 10 } } })
    await f.run()
    events = f.events
  } else {
    const d = direct("runTurn", replies)
    d.tools.register(run)
    await d.run({ interceptors, bounds: { maxToolDurationMs: 10 } })
    events = d.events
  }
  expect(log.at(-1)).toBe("after a cut TOOL_TIMEOUT")
  expect(results(events)).toEqual(["a TOOL_TIMEOUT"])
})

it("goes on after an approval that answered behind the time limit of its tool", async () => {
  const log: string[] = []
  const f = await fixture({ replies: [batch()], session: { runtimeLimits: { maxToolDurationMs: 10 },
    interceptors: [audit(log, at => at === "before a" ? sleep(25) : undefined), audit(log, undefined, "inner ")] } })
  expect(report(await f.run())).toBe("success TOOL_TIMEOUT")
  expect(log).toEqual(["before a", "inner before a cut", 'inner verdict a cut {"kind":"allow"}', 'verdict a cut {"kind":"allow"}'])
})

it.each(["outer", "inner"])("answers every waiting next() when the %s approval is cut off", async where => {
  const log: string[] = [], control = new AbortController()
  const act: Act = async (at, signal) => {
    if (at !== (where === "inner" ? "inner before a" : "before a")) return
    control.abort()
    await until(signal)
    await sleep(2)
  }
  const f = await fixture({ control, replies: [batch()],
    session: { interceptors: [audit(log, act), audit(log, act, "inner ")] } })
  expect(report(await settle(f.run()) as never)).toMatch(/^aborted/)
  expect(log).toEqual(["before a", where === "inner" ? "inner before a" : "inner before a cut",
    'inner verdict a cut {"kind":"allow"}', 'verdict a cut {"kind":"allow"}'])
})

it("hands an outer approval the error of the inner one after an abort", async () => {
  const log: string[] = [], control = new AbortController()
  const outer = { name: "outer", async before(_: Ctx, next: Next) {
    try { return await next() } catch (e) { log.push("caught " + (e as Error).message); throw e } finally { log.push("released") } } }
  const inner = { name: "inner", async before() { control.abort(); await sleep(2); throw Error("inner") } }
  const f = await fixture({ control, replies: [batch()], session: { interceptors: [outer, inner] } })
  await settle(f.run())
  expect(log).toEqual(["caught inner", "released"])
})

it("fires StopFailure and SessionEnd when the history fills up inside a turn", async () => {
  const seen: unknown[] = []
  const hooks = () => listen("SessionStart UserPromptSubmit StopFailure SessionEnd", (name, i) => { seen.push([name, i.turn, i.step]) })
  const turn = await fixture({ replies: [batch()], session: { historyLimits: { maxEntries: 3 }, lifecycleHooks: hooks() } })
  expect((await settle(turn.run()) as Error).message).toContain("history reached its 3-entry limit")
  expect(seen).toEqual([["SessionStart", undefined, undefined], ["UserPromptSubmit", undefined, undefined],
    ["StopFailure", 1, 1], ["SessionEnd", 1, 1]])
})
