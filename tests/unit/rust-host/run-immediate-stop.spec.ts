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
  return { bodies, requests: f.model.requests.length }
}

it.each([true, false])("honors a synchronous stop before paid work, streaming=%s", async stream => {
  const approvals = { async request() { return { kind: "allow" } } }
  const interceptors = [{ name: "ask", before() { return { kind: "ask", reason: "review" } } }]
  const lifecycleHooks = { PreToolUse: [{ handler() { return { systemMessage: "checking" } } }] }
  for (const [options, bodies] of [[{}, 1], [{ approvals, interceptors }, 0], [{ lifecycleHooks }, 0]] as const) {
    expect(await stop("step-start", stream, options)).toEqual({ bodies: 0, requests: 1 })
    expect(await stop("tool-call", stream, options)).toEqual({ bodies, requests: 1 })
  }
})
