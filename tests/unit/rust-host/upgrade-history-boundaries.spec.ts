import { fixture, round, settle } from "./upgrade-fixture"
import { it, expect } from "vitest"

async function hear(at: string, inject: boolean, abort: boolean) {
  const control = new AbortController()
  const { session, run } = await fixture({ control, def: { compaction: false } })
  if (!("history" in session)) throw Error("local")
  const rows: string[] = []
  let fired = false
  const res = await settle(run("hi", { onEvent({ type }: { type: string }) {
    rows.push(type)
    if (!fired && type === at) {
      fired = true
      if (inject) rows.push(String(session.inject("extra")))
      if (abort) control.abort(Error("mine"))
    }
  } }))
  const names = session.history.entries().map(row => row.event.kind)
  return [rows.join(" "), names.join(" "), res instanceof Error ? res.message : res.text]
}

it("accepts input and interruption at the same journal boundaries as the original session", async () => {
  const rows = []
  for (const at of ["step-end", "assistant-message", "assistant-text"]) {
    rows.push(await hear(at, false, true), await hear(at, true, false), await hear(at, true, true))
  }
  const next = " span-start step-start text-delta usage text-end span-end step-end assistant-message assistant-text"
  function trace(reply: string) {
    const start = "agent-start span-start turn-start span-start step-start text-delta usage text-end span-end step-end"
    return [start, reply, "span-end turn-end agent-end"].join(" ")
  }
  expect(rows).toEqual([
    [trace("assistant-message assistant-text"), "user assistant user", "mine"],
    [trace("3 assistant-message assistant-text" + next), "user assistant user assistant", "ok"],
    [trace("3 assistant-message assistant-text"), "user assistant user user", "mine"],
    [trace("assistant-message assistant-text"), "user assistant user", "mine"],
    [trace("assistant-message 3 assistant-text" + next), "user assistant user assistant", "ok"],
    [trace("assistant-message 3 assistant-text"), "user assistant user user", "mine"],
    [trace("assistant-message assistant-text"), "user assistant", "mine"],
    [trace("assistant-message assistant-text 3"), "user assistant user", "ok"],
    [trace("assistant-message assistant-text 3"), "user assistant user", "mine"],
  ])
})

it("keeps the reaction to a message that has no public text part", async () => {
  const image = { type: "image", source: { kind: "base64", mediaType: "image/png", data: "YQ==" } }
  const { session, run, model } = await fixture({ replies: [round([image])] })
  if (!("history" in session)) throw Error("local")
  let injected = false
  const rows: string[] = []
  const reply = await settle(run("hi", { onEvent({ type }: { type: string }) {
    if (type !== "assistant-message" && type !== "assistant-text") return
    rows.push(type)
    if (!injected) {
      injected = true
      session.inject("extra")
    }
  } }))
  rows.push(String(model.requests.length), reply instanceof Error ? reply.message : reply.text)
  expect(rows).toMatchInlineSnapshot(`
    [
      "assistant-message",
      "1",
      "",
    ]
  `)
})
