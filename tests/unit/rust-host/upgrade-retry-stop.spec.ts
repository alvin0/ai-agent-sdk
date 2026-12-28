import { expect, it } from "vitest"
import { fail, fixture, rejected, sleep, type Event } from "./upgrade-fixture"

async function stop(stream: boolean, decision: string, slow: boolean) {
  const log: string[] = []
  const control = new AbortController()
  const onEvent = (e: Event) => {
    if (e.type === "step-end") {
      log.push("end")
      control.abort(new Error("stop"))
    }
  }
  const hooks = { async onRequestError() {
    log.push("hook")
    if (slow) await sleep(15)
    return decision
  } }
  const f = await fixture({ control, session: { hooks }, event: onEvent,
    replies: [[{ type: "block-start", index: 0, blockType: "text" },
      { type: "text-delta", index: 0, text: "partial" }, ...fail(true)]] })
  if (stream) {
    const handle = f.session.stream("hi", { signal: control.signal })
    const error = rejected(handle.result)
    const events = async () => { for await (const event of handle) onEvent(event as Event) }
    await expect(events()).rejects.toThrow("stop")
    log.push((await error).message)
  } else log.push((await rejected(f.run())).message)
  log.push("calls " + f.model.requests.length)
  if (!("history" in f.session)) throw new Error("expected a local session")
  log.push(...f.session.history.messages().map(m => m.role))
  return log.join(" ")
}

it.each([true, false])("starts error handling before step-end, commits only ungranted replies (stream %s)",
  async stream => {
    expect(await stop(stream, "retry", false)).toMatchInlineSnapshot(`"hook end stop calls 1 user user"`)
    expect(await stop(stream, "retry", true)).toMatchInlineSnapshot(`"hook end stop calls 1 user assistant user"`)
    expect(await stop(stream, "fail", false)).toMatchInlineSnapshot(`"hook end stop calls 1 user assistant user"`)
  })
