import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { expect, it } from "vitest"
import { batch, call, fixture, say } from "./upgrade-fixture"

async function openSession(options?: Parameters<typeof fixture>[0]) {
  const { session, run } = await fixture(options)
  if (!("history" in session)) throw Error("expected a local session")
  return { session, run }
}

for (const how of ["event", "stream", "async"]) {
  it.each([false, true])(`publishes the journal after provider events via ${how}, slow %s`, async slow => {
    const { session } = await openSession({ slow })
    const rows: string[] = []
    function read({ type }: { type: string }) {
      if (!["usage", "text-end", "step-end", "assistant-message"].includes(type)) return
      const names = session.history.entries().map(row => row.event.kind)
      const count = session.snapshot().history.entries.length
      rows.push([type, names, count, session.hasUnansweredInput()].join(" "))
    }
    if (how === "stream") {
      for await (const event of session.stream("hi")) read(event)
    } else {
      await session.run("hi", { onEvent: how === "event" ? read : async event => { await undefined; read(event) } })
    }
    expect(rows).toEqual([
      "usage user 1 true",
      "text-end user 1 true",
      "step-end user,assistant 2 false",
      "assistant-message user,assistant 2 false",
    ])
  })
}

it.each(["event", "stream"])("keeps the call open while %s hears it", async how => {
  const { session } = await openSession({
    replies: [batch(say("work"), call())],
    session: { contextSections: [{ id: "one", async resolve() { return "s" } }] },
  })
  const rows: unknown[] = []
  function read({ type }: { type: string }) {
    if (type !== "tool-call") return
    rows.push(session.snapshot().history.entries.map(row => row.event.kind),
      session.hasUnansweredInput(), session.inject("more"))
  }
  if (how === "stream") {
    for await (const event of session.stream("hi")) read(event)
  } else {
    await session.run("hi", { onEvent: read })
  }
  expect(rows).toEqual([["user", "assistant", "tool-call"], false, 4])
})

it("appends an application message before the assistant at text-end", async () => {
  const { session } = await openSession()
  const history = session.history
  const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "side" }] })
  let saved = 0
  await session.run("hi", { onEvent(event) {
    if (event.type === "text-end") {
      saved = history.append({ kind: "user", message }).seq
    }
  } })
  expect([saved, ...history.entries().map(row => row.event.kind)]).toEqual([2, "user", "user", "assistant"])
})

it("publishes a tool-only assistant message with its call", async () => {
  const { session } = await openSession({ replies: [batch()] })
  const seen: string[][] = []
  await session.run("hi", { onEvent(event) {
    if (event.type === "assistant-message") seen.push(session.history.entries().map(row => row.event.kind))
  } })
  expect(seen[0]).toEqual(["user", "assistant", "tool-call"])
})

async function interrupt(action: string, maxEntries?: number) {
  const control = new AbortController()
  const sessionOptions = maxEntries ? { historyLimits: { maxEntries } } : {}
  const { session, run } = await openSession({ control, session: sessionOptions })
  const history = session.history
  const rows: string[] = []
  const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "side" }] })
  function note(event: string) {
    const entries = history.entries().map(row => row.event.kind)
    rows.push([event, entries.join(","), session.hasUnansweredInput()].join(" "))
  }
  let pending: Promise<unknown> | undefined
  function change() {
    if (action === "append") rows.push("append " + String(history.append({ kind: "user", message }).seq))
    if (action === "inject") rows.push("inject " + String(session.inject("side")))
    if (action === "close") pending = session.close()
    if (action === "reset") pending = Promise.resolve(session.reset())
  }
  await run("hi", { onEvent({ type }: { type: string }) {
    if (type === "usage") {
      note(type)
      try { change() } catch (error) { rows.push(String(error)) }
      pending = pending?.catch((error: unknown) => { rows.push(String(error)) })
    }
    if (type === "text-end") {
      note(type)
      if (!pending) control.abort()
    }
  } }).catch((error: Error) => { rows.push(error.message) })
  await pending
  note("final")
  return rows
}

it("keeps a manual append at usage on interruption", async () => {
  expect(await interrupt("append")).toMatchInlineSnapshot(`
    [
      "usage user true",
      "append 2",
      "text-end user,user true",
      "This operation was aborted",
      "final user,user,assistant,user false",
    ]
  `)
})

it("keeps an injection at usage on interruption", async () => {
  expect(await interrupt("inject")).toMatchInlineSnapshot(`
    [
      "usage user true",
      "inject 2",
      "text-end user true",
      "This operation was aborted",
      "final user,assistant,user,user true",
    ]
  `)
})

it("reports a full journal when the assistant arrives after a manual append", async () => {
  expect(await interrupt("append", 2)).toMatchInlineSnapshot(`
    [
      "usage user true",
      "append 2",
      "text-end user,user true",
      "history reached its 2-entry limit",
      "final user,user true",
    ]
  `)
})

it("can request close from usage", async () => {
  expect(await interrupt("close")).toMatchInlineSnapshot(`
    [
      "usage user true",
      "Error: cannot close an agent session while a run is active",
      "text-end user true",
      "final user,assistant false",
    ]
  `)
})

it("handles a reset requested at usage", async () => {
  expect(await interrupt("reset")).toMatchInlineSnapshot(`
    [
      "usage user true",
      "Error: cannot reset an agent session while a run is active",
      "text-end user true",
      "This operation was aborted",
      "final user,assistant,user false",
    ]
  `)
})

it("settles the pending journal when a listener throws at usage", async () => {
  const { session, run } = await openSession()
  const rows: string[] = []
  await run("hi", { onEvent({ type }: { type: string }) {
    if (type === "usage") {
      rows.push(session.snapshot().history.entries.map(row => row.event.kind).join(","))
      throw Error("stop at usage")
    }
  } }).catch((error: Error) => { rows.push(error.message) })
  rows.push(session.history.entries().map(row => row.event.kind).join(","))
  expect(rows).toMatchInlineSnapshot(`
    [
      "user",
      "user,assistant",
    ]
  `)
})
