import { expect, it } from "vitest"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call, fixture, rejected, say, sleep } from "./upgrade-fixture"

it.each([false, true])("finishes allowed interceptor calls at a tool-call stop, async %s", async delayed => {
  const control = new AbortController()
  const log: string[] = []
  const tool = defineTool({
    name: "t", description: "t", parameters: { type: "object" }, parse: value => value,
    isConcurrencySafe: () => true,
    async execute(_, ctx) {
      log.push("body")
      await sleep(4)
      log.push(ctx.signal?.aborted ? "aborted" : "done")
      return "result"
    },
  })
  const before = () => {
    log.push("before")
    return { kind: "allow" }
  }
  const after = () => {
    log.push("after")
    return { kind: "accept" }
  }
  const f = await fixture({
    control, def: { tools: [tool], compaction: false }, replies: [batch(say("work"), call(), call("b"))],
    session: { interceptors: [{ name: "around", before: delayed ? async () => before() : before,
      around(_: unknown, next: () => unknown) {
        log.push("around")
        return next()
      },
      after: delayed ? async () => after() : after }] },
    event(e) {
      if (e.type === "tool-call" && !control.signal.aborted) {
        log.push("stop")
        control.abort(new Error("mine"))
      }
    },
  })
  await rejected(f.run())
  expect(log).toEqual(["before", "around", "body", "stop", "aborted", "after"])
})

function stopAtTurn() {
  const control = new AbortController()
  return { control, event({ type }: { type: string }) {
    if (type === "turn-start") control.abort(new Error("mine"))
  } }
}

it("publishes the interrupted step after a synchronous beforeStep", async () => {
  const f = await fixture({ ...stopAtTurn(), def: { compaction: false },
    session: { hooks: { beforeStep: () => undefined } } })
  expect((await rejected(f.run())).message).toBe("mine")
  expect(f.types()).toBe("agent-start span-start turn-start span-start step-start span-end step-end " +
    "span-end turn-end agent-end")
  if (!("history" in f.session)) throw Error("expected a local session")
  expect(f.session.history.messages().at(-1)?.content).toEqual([
    expect.objectContaining({ text: expect.stringContaining("The previous request was interrupted") }),
  ])
  expect(f.model.requests).toHaveLength(0)
})

it("ends the turn before automatic compaction after a completed beforeStep", async () => {
  const log: string[] = []
  const f = await fixture({ ...stopAtTurn(), session: { hooks: { beforeStep() { log.push("before") } } } })
  expect((await rejected(f.run())).message).toBe("mine")
  expect(log).toEqual(["before"])
  expect(f.types()).toBe("agent-start span-start turn-start span-end turn-end agent-end")
  if (!("history" in f.session)) throw Error("expected a local session")
  expect(f.session.history.messages().at(-1)?.content).toEqual([
    expect.objectContaining({ text: expect.stringContaining("The previous request was interrupted") }),
  ])
  expect(f.model.requests).toHaveLength(0)
})

it("keeps submitted prompt context on a turn-start stop", async () => {
  const f = await fixture({ ...stopAtTurn(), session: {
    lifecycleHooks: { UserPromptSubmit: [{ handler: () => ({ additionalContext: "ctx" }) }] },
  } })
  await rejected(f.run())
  if (!("history" in f.session)) throw Error("expected a local session")
  expect(f.session.history.messages().at(1)?.content).toEqual([{ type: "text", text: "ctx" }])
})

it("publishes the request when the broker itself stops the run", async () => {
  const control = new AbortController()
  const f = await fixture({ control, replies: [batch(say("work"), call())], session: {
    interceptors: [{ name: "ask", before: () => ({ kind: "ask", reason: "q" }) }],
    approvals: { async request() {
      control.abort(new Error("mine"))
      return "allow"
    } },
  } })
  expect((await rejected(f.run())).message).toBe("mine")
  expect(f.events.map(event => event.type).filter(type => type.startsWith("tool-") || type === "approval-request"))
    .toEqual(["tool-call", "approval-request", "tool-result"])
})

it("combines context from prompts arriving during admission", async () => {
  let submit = 0
  let inject: () => void
  const f = await fixture({ def: { mode: "basic", compaction: false }, session: {
    lifecycleHooks: { UserPromptSubmit: [{ async handler() {
      const current = ++submit
      if (current === 1) inject()
      return { additionalContext: "context " + String(current) }
    } }] },
  } })
  inject = () => { f.session.inject("side") }
  await f.run()
  const expected = ["side", "hi", "context 1\n\ncontext 2"].map(text => [{ type: "text", text }])
  expect(f.model.requests[0]?.messages.map(row => row.content)).toEqual([
    [{ type: "text", text: expect.stringContaining("<task-memory>") }], ...expected,
  ])
})

it("reviews turn-start input before sending the first request", async () => {
  let inject: () => void
  const f = await fixture({ def: { mode: "basic", compaction: false }, session: {
    hooks: { async beforeStep() { await undefined } },
    lifecycleHooks: { UserPromptSubmit: [{ handler: () => undefined }] },
  }, event(e) { if (e.type === "turn-start") inject() } })
  inject = () => { f.session.inject("turn") }
  await f.run()
  const expected = ["hi", "turn"].map(text => [{ type: "text", text }])
  expect(f.model.requests[0]?.messages.map(row => row.content)).toEqual([
    [{ type: "text", text: expect.stringContaining("<task-memory>") }], ...expected,
  ])
})
