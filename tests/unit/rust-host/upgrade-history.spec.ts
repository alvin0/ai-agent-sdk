import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { answer, bare, batch, call, fail, fixture, rejected, report, say, tool } from "./upgrade-fixture"

it.each(["run", "inject"])("rejects an already recorded user message through %s", async method => {
  const f = await fixture({ slow: true })
  const msg = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "hi" }] })
  await f.run(msg)
  const message = "duplicate message id '" + msg.id + "'"
  if (method === "inject") expect(() => f.session.inject(msg)).toThrow(new TypeError(message))
  else {
    const e = await rejected(f.run(msg))
    expect(e).toMatchObject({ name: "AgentRunError", code: "AGENT_RUN_FAILED", message })
    expect(e.cause).toBeInstanceOf(TypeError)
    expect(report(e, "turn", "model-call", "skill", "memory"))
      .toBe("error OPERATION_FAILED skill=total1,success1 memory=total1,success1")
  }
  expect(f.session.snapshot().history.entries).toHaveLength(2)
  expect((await f.run("again")).text).toBe("ok")
  expect(f.model.requests).toHaveLength(2)
})

const duplicate = "You reused the tool-call id 'a'. A result pairs to exactly one call, so the repeat was not run " +
  "and only the first call of that id has a result. Give every call its own id, and call again if you still need " +
  "what the dropped one would have done."

it.each(["basic", "deep"])("keeps only the first use of an id in the next %s request", async mode => {
  const sizes: number[] = []
  const hooks = { afterToolBatch(rows: unknown[]) { sizes.push(rows.length) } }
  const f = await fixture({ def: { mode }, session: { hooks }, replies: [batch(call(), call("a", "t", '{"x":1}'))] })
  const r = bare(await f.run())
  expect(r.outcome.toolCalls).toBe(1)
  expect(sizes).toEqual([1])
  expect(f.events.find(e => e.type === "span-end")?.output)
    .toEqual({ text: "", commentary: [], reasoning: [], toolCalls: 1 })
  expect(f.model.requests[1]?.messages.slice(-3).map(m => m.content)).toEqual([
    [call()], [say(duplicate)], [{ type: "tool-result", toolCallId: "a", content: [say("1")], isError: false }],
  ])
  const next = f.model.requests.length
  await f.run("next")
  const history = f.model.requests[next]?.messages
  expect(history?.filter(m => m.content.some(b => b.type === "tool-call")).map(m => m.content)).toEqual([[call()]])
})

it.each([false, true])("drops an id from a previous run and limits the warning to continuing runs (error=%s)",
  async failed => {
    const reply = failed ? [...batch().slice(0, -1), ...fail()] : batch()
    const f = await fixture({ replies: [batch(), answer(), reply] })
    await f.run()
    const r = bare(await f.run("next"))
    expect(r.outcome.toolCalls).toBe(0)
    expect(r.outcome.reason.kind).toBe(failed ? "error" : "completed")
    expect(f.events.filter(e => e.type === "tool-call")).toHaveLength(1)
    const users = f.session.snapshot().history.entries.flatMap(({ event }) =>
      event.kind === "user" ? [event.message.content] : [])
    expect(users).toEqual([[say("hi")], [say("next")], ...failed ? [] : [[say(duplicate)]]])
  })

it.each([1, 4])("does not attach previous tool ids to a new user answer with %i work steps", async maxTurns => {
  const f = await fixture({ def: { maxTurns }, replies: [batch()],
    session: { runtimeLimits: { onExhausted: "stop" } } })
  await f.run()
  await f.run("next")
  const texts = f.events.filter(e => e.type === "assistant-text")
  const standalone = { timing: "standalone", afterToolCallIds: [] }
  expect(texts).toMatchObject(maxTurns === 1 ? [standalone]
    : [{ timing: "after-tools", afterToolCallIds: ["a"] }, standalone])
})

it.each([true, false])("marks reuse of a successful call on the result and span with parallel=%s", async safe => {
  const ran: string[] = []
  const f = await fixture({ slow: true, replies: [batch(), batch(call("b"))],
    def: { tools: [tool(id => ran.push(id), "t", safe)] },
    session: { runtimeLimits: { repeatToolWarningAt: 2, repeatToolLimit: 2 } } })
  await f.run()
  expect(ran).toEqual(["a"])
  const results = f.events.filter(e => e.type === "tool-result")
  expect(results).toHaveLength(2)
  expect(results[0]).not.toHaveProperty("recovered")
  expect(results[1]).toMatchObject({ recovered: true, dispatched: false,
    result: { value: 1, meta: { recovered: true, duplicateOfCallId: "a" } } })
  const spans = f.events.filter(e => e.attributes?.["gen_ai.tool.name"] === "t")
  expect(spans.map(e => e.attributes?.["sdk.tool.recovered"])).toEqual([undefined, true])
  expect(spans[1]?.trace).toEqual(results[1]?.trace)
})

it.each([true, false])("adds the interruption note only after onTurnEnd returns (throw=%s)", async throws => {
  const control = new AbortController()
  const seen: number[] = []
  const f = await fixture({ slow: true, control, event(e) { if (e.type === "text-delta") control.abort(Error("stop")) },
    session: { hooks: { onTurnEnd() {
      seen.push(f.session.snapshot().history.entries.length)
      if (throws) throw Error("hook")
    } } } })
  const e = await rejected(f.run())
  expect(e.message).toBe(throws ? "hook" : "stop")
  expect(seen).toEqual([2])
  const entries = f.session.snapshot().history.entries
  expect(entries).toHaveLength(throws ? 2 : 3)
  if (!throws) expect(entries.at(-1)?.event).toMatchObject({ kind: "user", message: {
    source: { kind: "app", producer: "turn-interrupted" },
    content: [say("The previous request was interrupted before it finished. " +
      "Use the next message to determine what to do next.")],
  } })
})
