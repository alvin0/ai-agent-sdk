import { expect, it } from "vitest"
import { batch, fixture, rejected, tool } from "./upgrade-fixture"

async function stop(type: string, stream: boolean, session: object) {
  let bodies = 0
  const control = new AbortController()
  const event = (e: { type: string }) => {
    if (e.type === type) control.abort(Error("stop"))
  }
  const f = await fixture({ replies: [batch()], control, event, session,
    def: { tools: [tool(() => ++bodies)] } })
  if (stream) {
    const handle = f.session.stream("hi", { signal: control.signal })
    const failure = rejected(handle.result)
    try {
      for await (const e of handle) event(e)
    } catch (error) { expect(error).toBeInstanceOf(Error) }
    await failure
  } else {
    await rejected(f.run())
  }
  expect(control.signal.aborted).toBe(true)
  return [f.model.requests.length, bodies]
}

it("starts the request at step-start and the unguarded body at tool-call", async () => {
  const approvals = { async request() { return { kind: "allow" } } }
  const interceptors = [{ name: "ask", before() { return { kind: "ask", reason: "review" } } }]
  const lifecycleHooks = { PreToolUse: [{ handler() { return { systemMessage: "checking" } } }] }
  const rows = []
  for (const stream of [true, false]) {
    for (const options of [{}, { approvals, interceptors }, { lifecycleHooks }]) {
      const [requests] = await stop("step-start", stream, options)
      const [, bodies] = await stop("tool-call", stream, options)
      rows.push(`requests ${requests}, bodies ${bodies}`)
    }
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      "requests 1, bodies 1",
      "requests 1, bodies 0",
      "requests 1, bodies 0",
      "requests 1, bodies 1",
      "requests 1, bodies 0",
      "requests 1, bodies 0",
    ]
  `)
})

it("lets an abort at tool-call cancel an already started synchronous result", async () => {
  const control = new AbortController()
  const order: string[] = []
  const f = await fixture({ replies: [batch()], control, event(event) {
    if (event.type === "tool-call") {
      order.push("called")
      control.abort(Error("stop"))
    }
    if (event.type === "tool-result") order.push(event.result?.error?.code ?? "success")
  }, def: { tools: [tool(() => order.push("started"))] } })
  await rejected(f.run())
  expect(order).toMatchInlineSnapshot(`
    [
      "started",
      "called",
      "TOOL_ABORTED",
    ]
  `)
})
