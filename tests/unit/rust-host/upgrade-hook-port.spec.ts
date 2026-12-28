import { AsyncLocalStorage } from "node:async_hooks"
import { expect, it } from "vitest"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fixture, say, settle, sleep, tool } from "./upgrade-fixture"

const request = (...calls: object[]) => [...answer("x").slice(0, 2), ...batch(say("x"), ...calls)]

it.each(["assistant-text", "tool-call", "second-span"])("classifies both siblings on a stop at %s", async point => {
  const checked: number[] = []
  const bodies: string[] = []
  const control = new AbortController()
  const t = defineTool({ name: "t", description: "t", parameters: { type: "object" },
    isConcurrencySafe(input) { checked.push((input as { n: number }).n); return true },
    async execute(_, context) { bodies.push(context.callId); await sleep(4); return 1 },
  })
  let started = false
  let spans = 0
  const f = await fixture({ def: { tools: [t] }, control,
    replies: [request(call("a", "t", '{"n":1}'), call("b", "t", '{"n":2}'))],
    event({ type }) {
      if (type === "assistant-text") started = true
      if (started && type === "span-start") spans++
      if (point === "tool-call" && type === point) control.abort()
      if (type === "assistant-text" && point === type ||
        point === "second-span" && type === "span-start" && spans === 2) queueMicrotask(() => control.abort())
    },
  })
  await settle(f.run())
  expect(checked).toEqual([1, 2])
  expect(bodies).toEqual(point === "assistant-text" ? [] : ["a"])
  expect(f.events.filter(e => e.type === "tool-call" || e.type === "tool-result").map(e => e.type))
    .toEqual(["tool-call", "tool-call", "tool-result", "tool-result"])
})

it("keeps an exclusive call behind its sibling if the classifier throws", async () => {
  const order: string[] = []
  const t = defineTool({ name: "t", description: "t", parameters: { type: "object" },
    isConcurrencySafe() { throw 7 },
    async execute(_, context) {
      order.push(context.callId)
      await sleep(2)
      order.push(context.callId + " done")
      return 1
    },
  })
  const f = await fixture({ def: { tools: [t] }, replies: [batch(call("a"), call("b"))] })
  await f.run()
  expect(order).toEqual(["a", "a done", "b", "b done"])
})

it("enters before on the opening span's first reaction", async () => {
  const control = new AbortController()
  const seen: boolean[] = []
  let started = false
  const f = await fixture({ control, replies: [request(call())],
    session: { interceptors: [{ name: "first", async before() {
      seen.push(control.signal.aborted)
      await undefined
      return { kind: "allow" }
    } }] },
    event({ type }) {
      if (type === "assistant-text") started = true
      if (started && type === "span-start") queueMicrotask(() => control.abort())
    },
  })
  await settle(f.run())
  expect(seen).toEqual([false])
})

it.each([false, true])("keeps one mutable call and the caller's async context with observation %s", async runtime => {
  const storage = new AsyncLocalStorage<string>()
  const seen: unknown[] = []
  let saved: object
  class Interceptor {
    name = "audit"
    async before(context: { mark?: string }) {
      saved = context
      context.mark = this.name
      await Promise.resolve()
      seen.push(storage.getStore())
      return { kind: "allow", get reason(): never { throw Error("unused") } }
    }
    around(context: { mark?: string }, next: () => Promise<unknown>) {
      seen.push(this.name, saved === context, context.mark)
      return next()
    }
    async after(context: object) {
      seen.push(saved === context, storage.getStore())
      return { kind: "accept", get feedback(): never { throw Error("unused") } }
    }
  }
  const f = await fixture({ def: { tools: [tool()] }, replies: [batch()], runtime,
    session: { interceptors: [new Interceptor()] } })
  await storage.run("outer", () => f.run())
  expect(seen).toEqual(["outer", "audit", true, "audit", true, "outer"])
})

it("does not read a callback's own call property or unused fields of its decision", async () => {
  const log: string[] = []
  const entry = {
    name: "methods",
    async before() {
      log.push(this.name)
      return {
        get kind() { log.push("before kind"); return "allow" as const },
        get reason(): never { throw Error("unused") },
      }
    },
    around(_: object, next: () => Promise<unknown>) { log.push(this.name); return next() },
    async after() {
      log.push(this.name)
      return {
        get kind() { log.push("after kind"); return "accept" as const },
        get content(): never { throw Error("unused") },
      }
    },
  }
  for (const method of [entry.before, entry.around, entry.after]) {
    Object.defineProperty(method, "call", { get() { throw Error("unexpected call read") } })
  }
  const f = await fixture({ def: { tools: [tool()] }, replies: [batch()], session: { interceptors: [entry] } })
  await f.run()
  expect(log).toEqual(["methods", "before kind", "before kind", "methods", "methods", "after kind"])
})

it("replaces the arguments again after next resolves and keeps each callback's view", async () => {
  const seen: unknown[] = []
  const t = defineTool({ name: "t", description: "t", parameters: { type: "object" },
    async execute(value) { seen.push(value); return 1 } })
  const outer = {
    name: "outer",
    rewritesArguments() { return true },
    async before(call: { args: unknown; replaceArgs(value: unknown): void }, next: () => Promise<unknown>) {
      call.replaceArgs({ n: 1 })
      const answer = await next()
      call.replaceArgs({ n: 2 })
      seen.push(call.args)
      return answer
    },
    async after(call: { args: unknown }) { seen.push(call.args); return { kind: "accept" } },
  }
  const inner = {
    name: "inner",
    async before(call: { args: unknown }) { seen.push(call.args); return { kind: "allow" } },
  }
  const f = await fixture({ def: { tools: [t] }, replies: [batch()], session: { interceptors: [outer, inner] } })
  await f.run()
  expect(seen).toEqual([{ n: 1 }, {}, { n: 2 }, { n: 2 }])
})

it("keeps a timed exclusive preparation behind its parallel sibling", async () => {
  const seen: string[] = []
  const t = defineTool({ name: "t", description: "t", parameters: { type: "object" },
    isConcurrencySafe(value) {
      const key = (value as { key: string }).key
      seen.push("check " + key)
      return key === "a"
    },
    async execute(_, context) {
      seen.push(context.callId)
      await sleep(2)
      seen.push(context.callId + " done")
      return 1
    },
  })
  const f = await fixture({ def: { tools: [t] }, session: {
    runtimeLimits: { maxToolDurationMs: 1000 },
    interceptors: [{ name: "review", async after() { return { kind: "accept" } } }],
  }, replies: [batch(call("a", "t", '{"key":"a"}'), call("b", "t", '{"key":"b"}'))] })
  await f.run()
  expect(seen.filter(item => item.startsWith("check"))).toEqual(["check a", "check b"])
  expect(seen.filter(item => !item.startsWith("check"))).toEqual(["a", "a done", "b", "b done"])
})

it("lets a stop on assistant text precede the first parallel PreToolUse", async () => {
  const control = new AbortController()
  const seen: string[] = []
  const t = defineTool({ name: "t", description: "t", parameters: { type: "object" },
    isConcurrencySafe: () => true,
    async execute() { seen.push("body"); return 1 },
  })
  const f = await fixture({ control, def: { tools: [t] }, replies: [request(call("a"), call("b"))],
    session: { lifecycleHooks: { PreToolUse: [{ handler() { seen.push("pre") } }] } },
    event({ type }) { if (type === "assistant-text") control.abort() },
  })
  await settle(f.run())
  expect(seen).toEqual([])
  expect(f.events.filter(e => e.type === "tool-result")).toHaveLength(2)
})
