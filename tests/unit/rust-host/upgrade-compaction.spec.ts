import { expect, it } from "vitest"
import { answer, batch, fail, fixture, rejected, report, skills } from "./upgrade-fixture"

const long = "one two three four five six seven eight nine ten ".repeat(60)

it.each(["basic", "deep"])("reuses the pressure check model in %s mode", async mode => {
  const f = await fixture({ def: { mode }, replies: [batch()] })
  await f.run()
  await f.run("again")
  expect(f.model.lookups).toEqual(mode === "basic" ? [1, 3, 4] : [1, 3, 4, 5, 6, 7, 8, 9])
})

it("announces automatic compaction with turn and step on each hook", async () => {
  const seen: string[] = []
  const handler = (name: string) => ({ turn, step }: { turn: number; step: number }) => {
    seen.push([name, turn, step].join("/"))
  }
  const f = await fixture({ def: { compaction: { auto: true, retainTokens: 20, maxInputTokens: 1000 } },
    session: { lifecycleHooks: { PreCompact: [{ handler: handler("pre") }],
      PostCompact: [{ handler: handler("post") }] },
      hooks: { beforeStep: handler("beforeStep"), onTurnEnd: handler("end") } } })
  await f.run(long.repeat(3))
  await f.run("two")
  const start = "agent-start span-start turn-start "
  const end = "span-start step-start text-delta usage text-end span-end step-end " +
    "assistant-message assistant-text span-end turn-end agent-end"
  const compact = "span-start compaction-start compaction-end span-end "
  expect(f.types()).toBe(start + end + " " + start + compact + end)
  expect(seen).toEqual(["beforeStep/1/1", "end//", "pre/2/1", "post/2/1", "beforeStep/2/1", "end//"])
})

function summary(mode: string, control: AbortController) {
  if (mode === "abortInModel") control.abort(Error("stop it"))
  if (mode === "modelThrows") throw Error("model down")
  if (mode === "modelError") return fail(false, "RATE_LIMITED", "slow down")
  if (mode === "modelTool") return batch()
  if (mode === "modelEmpty") return answer("")
  return answer(mode === "modelLong" ? long.repeat(9) : "short summary")
}

async function prepare(mode: string) {
  const control = new AbortController()
  const f = await fixture({ replies: [answer(long), answer(long), answer(long), () => summary(mode, control)],
    def: { compaction: { maxInputTokens: 100000 } } })
  for (let i = 0; i < 3; i++) await f.run(long)
  return { ...f, control }
}

it.each([
  ["modelThrows", "model down"], ["modelError", "slow down"], ["modelEmpty", "compaction summarizer produced no text"],
  ["modelLong", "compaction summary did not shrink selected context (6686 >= 741 estimated tokens)"],
  ["modelTool", "compaction summarizer attempted a tool call"], ["resolveThrows", "no model"],
  ["closed", "agent session is closed"], ["during", "cannot compact an agent session while a run is active"],
])("rejects manual compaction for %s", async (mode, message) => {
  const f = await prepare(mode)
  let resolves = 0
  if (mode === "closed") await f.session.close()
  if (mode === "resolveThrows") f.model.onResolve = () => { if (++resolves >= 2) throw Error("no model") }
  const pending = mode === "during" ? f.run("more") : undefined
  const error = await rejected(f.session.compact())
  await pending
  expect(error.message).toBe(message)
  expect(f.session.snapshot().history.entries).toHaveLength(mode === "closed" ? 6 : 8)
})

it.each(["preAbort", "abortInModel"])("rejects manual compaction with the caller's reason on %s", async mode => {
  const { session, control } = await prepare(mode)
  if (mode === "preAbort") control.abort(Error("early"))
  const error = await rejected(session.compact({ signal: control.signal }))
  expect(error).toBe(control.signal.reason)
  expect(error.message).toBe(mode === "preAbort" ? "early" : "stop it")
})

it.each(["first", "later"])("reports a skill listing failure on the %s lookup during manual compaction", async mode => {
  let lists = 0
  const source = skills(async () => {
    if (++lists > (mode === "later" ? 1 : 0)) throw Error("list " + String(lists))
    return []
  })
  const f = await fixture({ runtime: true, def: { skills: source, compaction: { maxInputTokens: 100000 } } })
  if (mode === "later") await f.run(long)
  const e = await rejected(f.session.compact())
  expect(e).toMatchObject({ name: "AgentRunError", message: "Agent run did not complete" })
  expect(report(e, "compaction")).toBe("error OPERATION_FAILED OPERATION_FAILED")
  expect(e.report.delivery).toMatchObject({ complete: true, acceptedCritical: 5, rejectedCritical: 0,
    pendingCritical: 0 })
})

it.each(["blocked", "stopped", "hookThrows", "postStops", "postThrows"])(
  "reports the manual compaction hook decision for %s", async mode => {
    let calls = 0
    const handler = () => {
      calls++
      if (mode === "blocked") return { decision: "block", reason: "no" }
      if (mode === "stopped" || mode === "postStops") return { continue: false, stopReason: "halt" }
      throw Error("hook")
    }
    const lifecycleHooks = { [mode.startsWith("post") ? "PostCompact" : "PreCompact"]: [{ handler }] }
    const replies = [answer(long), answer(long), answer(long), answer("short summary")]
    const f = await fixture({ runtime: true, replies,
      def: { compaction: { maxInputTokens: 100000 }, lifecycleHooks } })
    for (let i = 0; i < 3; i++) await f.run(long)
    const compact = f.session.compact()
    if (mode === "blocked") expect(await compact).toBeNull()
    else if (mode === "postStops" || mode === "stopped") {
      const e = await rejected(compact)
      expect(e.message).toBe("Agent run did not complete")
      expect(report(e, "hook", "compaction")).toBe(
        "error LIFECYCLE_HOOK_STOP LIFECYCLE_HOOK_STOP compaction=total1,error1 hook=total1,success1")
    } else {
      expect(await compact).toMatchObject({ summary: "short summary", report: { status: "success",
        operationCounts: { hook: { total: 1, error: 1 }, compaction: { total: 1, success: 1 } },
        errors: [{ code: "OPERATION_FAILED" }] } })
    }
    expect(calls).toBe(1)
    const prevented = mode === "blocked" || mode === "stopped"
    expect(f.model.requests).toHaveLength(prevented ? 3 : 4)
    expect(f.session.snapshot().history.entries).toHaveLength(prevented ? 6 : 10)
  })

it("runs pending input without task memory", async () => {
  const f = await fixture()
  f.session.inject("queued")
  await f.session.runPending()
  expect(f.session.snapshot().memory?.items).toEqual([])
})
