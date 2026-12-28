import { expect, it } from "vitest"
import { answer } from "./upgrade-fixture"
import { act, batch, call, sleep, tell, type Story } from "./upgrade-story-fixture"

const stop = (story: Story) => {
  story.log.push("stop")
  story.control.abort(Error("stop"))
}
const heard = (story: Story, ...names: string[]) => Object.fromEntries(names.map(name => [name, [{
  handler: () => { story.log.push(name) },
}]]))
const both = async <T>(run: (how: "run" | "stream") => Promise<T>) => [await run("run"), await run("stream")]

it("sends no request when the application stops at its span", async () => {
  const requests = await both(async how => {
    const told = await tell({ show: /^turn-end/, how, replies: [answer()], on: { "span-start chat": stop } })
    return { calls: told.log, events: told.events }
  })
  expect(requests).toMatchInlineSnapshot(`
    [
      {
        "calls": [
          "stop",
          "threw stop",
        ],
        "events": [
          "turn-end",
        ],
      },
      {
        "calls": [
          "stop",
          "threw stop",
        ],
        "events": [
          "turn-end",
        ],
      },
    ]
  `)
})

it("sends no second request when the application stops at the span behind the tools", async () => {
  const requests = await both(async how => {
    let spans = 0
    const told = await tell({ show: /^(tool-result|turn-end)/, how, replies: [batch(call("a")), answer()],
      every: (name, story) => { if (name === "span-start chat" && ++spans === 2) stop(story) } })
    return { calls: told.log, events: told.events }
  })
  expect(requests).toMatchInlineSnapshot(`
    [
      {
        "calls": [
          "request with 2",
          "stop",
          "threw stop",
        ],
        "events": [
          "tool-result a",
          "turn-end",
        ],
      },
      {
        "calls": [
          "request with 2",
          "stop",
          "threw stop",
        ],
        "events": [
          "tool-result a",
          "turn-end",
        ],
      },
    ]
  `)
})

it("runs no hook of the batch or the session behind an abort", async () => {
  const told = await tell({ show: /^(step|turn|tool)-(end|result)/, replies: [batch(call("a"))],
    session: story => ({ lifecycleHooks: heard(story, "PostToolUse", "PostToolBatch", "SessionEnd", "StopFailure") }),
    on: { "tool-result": stop } })
  expect(told).toMatchInlineSnapshot(`
    {
      "events": [
        "tool-result a",
      ],
      "history": [
        "user: hi",
        "assistant: call a",
        "user: result a",
      ],
      "log": [
        "request with 2",
        "PostToolUse",
        "stop",
        "threw model stream was aborted",
      ],
    }
  `)
})

const interrupted = (when: "beside" | "end") => tell({ show: /^turn-end/, def: { tools: [act("t", 20)] },
  replies: [batch(call("a"))],
  session: story => ({ hooks: { async onTurnEnd() {
    if (when === "end") story.inject("wait")
    await sleep(2)
  } } }),
  on: { "tool-call": story => {
    setTimeout(() => {
      if (when === "beside") story.inject("wait")
      stop(story)
    }, 5)
  } } })

it("writes a waiting message before the note of the interruption", async () => {
  expect((await interrupted("beside")).history).toMatchInlineSnapshot(`
    [
      "user: hi",
      "assistant: call a",
      "user: failed a",
      "user: wait",
      "user: The previous request was interrupted bef",
    ]
  `)
  expect((await interrupted("end")).history).toMatchInlineSnapshot(`
    [
      "user: hi",
      "assistant: call a",
      "user: failed a",
      "user: wait",
      "user: The previous request was interrupted bef",
    ]
  `)
})
