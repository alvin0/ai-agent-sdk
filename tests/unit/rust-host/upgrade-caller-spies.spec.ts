import { expect, it, vi } from "vitest"
import { fixture } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

async function observe(previous: boolean) {
  const f = await fixture()
  if (previous) await f.run("first")
  if (!("history" in f.session)) throw Error("expected session")
  const { history, memory } = f.session
  const append = vi.spyOn(history, "append")
  const render = vi.spyOn(memory, "render").mockReturnValue("visible")
  const capture = vi.spyOn(memory, "captureOriginalObjective")
  const surface = vi.spyOn(history, "surface")
  const messages = vi.spyOn(history, "messages")
  await f.run("second")
  return [append.mock.calls.map(([event]) => event.kind), render.mock.calls.length > 0,
    capture.mock.calls.length > 0, surface.mock.calls.length > 0, messages.mock.calls.length > 0,
    history.entries().map(row => row.event.kind),
    f.model.requests.at(-1)?.messages.map(row => row.content[0]?.type === "text" && row.content[0].text)]
}

it("reads instance methods even when a session has already run", async () => {
  const results = []
  for (const previous of [false, true]) {
    results.push(await observe(previous))
  }
  expect(results).toMatchInlineSnapshot(`
    [
      [
        [
          "user",
          "assistant",
        ],
        true,
        true,
        true,
        true,
        [
          "user",
          "assistant",
        ],
        [
          "visible",
          "second",
        ],
      ],
      [
        [
          "user",
          "assistant",
        ],
        true,
        true,
        true,
        true,
        [
          "user",
          "assistant",
          "user",
          "assistant",
        ],
        [
          "visible",
          "first",
          "ok",
          "second",
        ],
      ],
    ]
  `)
})

it("keeps observing a direct history after it has already been used", async () => {
  const results = []
  for (const entry of entries) {
    const f = direct(entry, [])
    await f.run()
    const append = vi.spyOn(f.history, "append")
    const messages = vi.spyOn(f.history, "messages")
    await f.run()
    results.push([append.mock.calls.map(([event]) => event.kind), messages.mock.calls.length > 0])
  }
  expect(results).toMatchInlineSnapshot(`
    [
      [
        [
          "assistant",
        ],
        true,
      ],
      [
        [
          "assistant",
        ],
        true,
      ],
    ]
  `)
})
