import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { ToolError } from "@alvin0/ai-agent-sdk-core/tools"
import { batch, fail, fixture, rejected, Script, tool } from "./upgrade-fixture"
import { direct, listen } from "./upgrade-direct-fixture"

it.each(["provider", "callback"])("ends a failed %s run before returning and starts the next run",
  async mode => {
    const seen: unknown[] = []
    let first = true
    const f = await fixture({ replies: mode === "provider" ? [fail()] : [],
      session: { lifecycleHooks: listen("SessionStart SessionEnd SubagentStop", (k, i) => {
        seen.push([k, i.reason, i.turn, i.step])
      }), ...mode === "callback" ? { hooks: { beforeStep() {
        if (first) throw Error("first")
      } } } : {} } })
    const r = mode === "provider" ? await f.run() : await rejected(f.run())
    const start = ["SessionStart", undefined, undefined, undefined]
    const end = ["SessionEnd", "error", 1, 1]
    expect(seen).toEqual([start, end])
    expect(r.report.operationCounts.hook).toMatchObject({
      total: mode === "callback" ? 3 : 5, success: mode === "provider" ? 5 : 2,
    })
    first = false
    expect((await f.run("again")).text).toBe("ok")
    expect(seen).toEqual([start, end, start])
    await f.session.close()
    expect(seen).toEqual([start, end, start, ["SessionEnd", "close", undefined, undefined]])
  })

it.each(["generate", "stream"])("runtime agent %s closes the temporary session exactly once", async method => {
  const seen: unknown[] = []
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(new Script([])) } })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  try {
    const lifecycleHooks = listen("SessionStart SessionEnd SubagentStop", (name, i) => {
      seen.push([name, i.reason])
    })
    const agent = runtime.agent({ id: "a", instructions: "x", model: { provider: "p", id: "test" }, lifecycleHooks })
    if (method === "generate") expect((await agent.generate("hi")).text).toBe("ok")
    else {
      const stream = agent.stream("hi")
      const types = []
      for await (const event of stream) types.push(event.type)
      expect(types.at(-1)).toBe("usage")
      expect((await stream.result).text).toBe("ok")
    }
    expect(seen).toEqual([["SessionStart", undefined], ["SessionEnd", "close"]])
  } finally { await runtime.close() }
})

for (const coded of [false, true]) {
  it.each(["beforeStep", "onTurnEnd", "beforeCompletion", "afterToolBatch"])(
    "%s failure reaches StopFailure " + (coded ? "with its code" : "without a synthetic error code"),
    async place => {
      const seen: unknown[] = []
      const thrown = Object.assign(Error("broke"), coded ? { code: "MINE" } : {})
      const crash = async () => { throw thrown }
      const lifecycleHooks = listen("StopFailure SubagentStop", (name, i) => {
        seen.push([name, i.error, i.reason])
        return { continue: false, stopReason: "secondary" }
      })
      const f = await fixture({ replies: [batch()],
        session: { lifecycleHooks, hooks: { [place]: crash } } })
      const error = await rejected(f.run())
      expect(error.message).toBe("broke")
      const payload = coded ? { message: "broke", code: "MINE" } : { message: "broke" }
      expect(seen).toEqual([["StopFailure", payload,
        { kind: "error", failure: { message: "broke", code: coded ? "MINE" : "TURN_RUNTIME_ERROR" } }]])
      const root = f.events.find(e => e.type === "span-start")?.trace?.spanId
      expect(f.events.at(-1)).toMatchObject({ type: "span-end", trace: { spanId: root },
        status: "error", error: { type: "Error", ...payload } })
    })
}

it("a fatal tool error reaches StopFailure and survives a hook stop", async () => {
  const seen: unknown[] = []
  const fatal = tool(() => { throw ToolError.fatal("fatal", "FATAL") })
  const f = await fixture({ replies: [batch()], def: { tools: [fatal] },
    session: { lifecycleHooks: listen("StopFailure SubagentStop", (k, i) => {
      seen.push([k, i.error, i.reason])
      return { continue: false, stopReason: "secondary" }
    }) } })
  const failure = { code: "FATAL", message: "fatal" }
  expect(await rejected(f.run())).toMatchObject(failure)
  expect(seen).toEqual([["StopFailure", failure, { kind: "error", failure }]])
  expect(f.events.at(-1)).toMatchObject({ type: "span-end", status: "error", error: failure })
})

it.each(["PreToolUse", "Stop", "PostToolUse"])("runAgent throws the stop reason from %s", async name => {
  const f = direct("runAgent", [batch()])
  const lifecycleHooks = listen(name, () => ({ continue: false, stopReason: "halt" }))
  const error = { code: "LIFECYCLE_HOOK_STOP", message: "halt" }
  expect(await rejected(f.run({ lifecycleHooks }))).toMatchObject(error)
  expect(f.events.at(-1)).toMatchObject({ type: "span-end", status: "error", error })
})

it.each([true, false])("runAgent closes the root as aborted when beforeStep aborts and throws=%s", async throws => {
  const f = direct("runAgent", [], true)
  const control = new AbortController()
  const seen: string[] = []
  const lifecycleHooks = listen("StopFailure SubagentStop", k => { seen.push(k) })
  const run = f.run({ signal: control.signal, lifecycleHooks, hooks: { beforeStep() {
    control.abort()
    if (throws) throw Error("late")
  } } })
  await run.catch(() => undefined)
  expect(seen).toEqual([])
  expect(f.model.requests).toHaveLength(0)
  const root = f.events.find(e => e.type === "span-start")?.trace?.spanId
  expect(f.events.filter(e => e.type === "span-end")).toMatchObject([
    { status: "aborted", trace: { spanId: root } },
  ])
})

it.each(["SessionStart", "UserPromptSubmit"])("ends a run refused by %s without a turn or step", async name => {
  const seen: unknown[] = []
  const f = await fixture({ session: { lifecycleHooks: listen(name + " SessionEnd", (k, i) => {
    seen.push([k, i.turn, i.step, i.reason])
    return k === name ? { continue: false, stopReason: "refused" } : undefined
  }) } })
  expect(await rejected(f.run())).toMatchObject({ code: "LIFECYCLE_HOOK_STOP", message: "refused" })
  expect(seen).toEqual([[name, undefined, undefined, undefined], ["SessionEnd", undefined, undefined, "error"]])
  expect(f.events).toEqual([])
})

it("reports the checkpoint failure to StopFailure before a model call", async () => {
  const seen: unknown[] = []
  const f = await fixture({ session: { hooks: { checkpoint() { throw Error("disk") } },
    lifecycleHooks: listen("StopFailure SubagentStop", (k, i) => { seen.push([k, i.error, i.reason]) }) } })
  const failure = { message: "history checkpoint failed: disk", code: "CHECKPOINT_FAILED" }
  const reason = { kind: "error", failure }
  expect(await f.run()).toMatchObject({ outcome: { reason } })
  expect(seen).toEqual([["StopFailure", failure, reason]])
  expect(f.model.requests).toHaveLength(0)
})

it("a failing advisory context section does not trigger StopFailure", async () => {
  const seen: string[] = []
  const f = await fixture({ replies: [batch()], def: { contextSections: [{ id: "s",
    resolve() { seen.push("section"); throw Error("missing") } }] },
    session: { lifecycleHooks: listen("StopFailure Stop", k => { seen.push(k) }) } })
  expect((await f.run()).text).toBe("ok")
  expect(seen).toEqual(["section", "section", "Stop"])
})

it("invalid input starts and ends a failed session run before the first turn", async () => {
  const seen: unknown[] = []
  const f = await fixture({ session: { lifecycleHooks: listen("SessionStart SessionEnd", (k, i) => {
    seen.push([k, i.reason, i.turn, i.step])
  }) } })
  const error = await rejected(f.run(5))
  expect(error.message).toBe("agent input message must have role user")
  expect(seen).toEqual([["SessionStart", undefined, undefined, undefined],
    ["SessionEnd", "error", undefined, undefined]])
  expect(error.report.operationCounts.hook).toMatchObject({ total: 2, success: 2 })
})
