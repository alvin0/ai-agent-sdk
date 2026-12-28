import { Readable } from "node:stream"
import { expect, it } from "vitest"
import { defineAgent, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { runAgent, runTurn } from "@alvin0/ai-agent-sdk-core/agent"
import { direct } from "./upgrade-direct-fixture"
import { round, say, sleep } from "./upgrade-fixture"

const config = { provider: "p", model: "gpt-6-luna" }
const parts: StreamChunk[] = [
  { type: "text-delta", index: 0, text: "a" },
  { type: "text-delta", index: 0, text: "b" },
  { type: "text-delta", index: 0, text: "c" },
  ...round([say("abc")]),
]
async function destroy(stream: AsyncIterable<unknown>, at: number) {
  const node = Readable.from(stream)
  let count = 0
  try {
    for await (const _ of node) if (++count === at) node.destroy(Error("gone"))
  } catch (e) { expect((e as Error).message).toBe("gone") }
  await sleep(20)
}
async function leave(stream: AsyncIterable<unknown>, at: number, how: string, signal: AbortController) {
  if (how === "destroy") return destroy(stream, at)
  const iterator = stream[Symbol.asyncIterator]()
  for (let i = 0; i < at; i++) await iterator.next()
  if (how === "throw") return iterator.throw!(Error("gone")).catch(() => undefined)
  if (how === "abort") {
    signal.abort(Error("stop"))
    while (!(await iterator.next()).done) { /* drain */ }
    return
  }
  await iterator.return?.()
}
async function partial(mode: "runTurn" | "runAgent", at: number) {
  const values = []
  for (const how of ["destroy", "throw", "return", "abort"]) {
    const { history, tools, registry } = direct(mode, [parts])
    const controller = new AbortController()
    const stream = (mode === "runTurn" ? runTurn : runAgent)({
      history, tools, config, registry, signal: controller.signal,
    })
    await leave(stream, at, how, controller)
    const rows = history.messages().filter(m => m.role === "assistant")
    values.push(rows.flatMap(m => m.content.map(b => b.type === "text" ? b.text : b.type)).join(""))
  }
  return values
}
it("retains the partial answer when a stream closes during the first read", async () => {
  expect([await partial("runAgent", 4), await partial("runAgent", 5),
    await partial("runAgent", 6), await partial("runTurn", 5)]).toMatchInlineSnapshot(`
      [
        [
          "a",
          "",
          "",
          "",
        ],
        [
          "ab",
          "a",
          "a",
          "a",
        ],
        [
          "abc",
          "a",
          "ab",
          "a",
        ],
        [
          "ab",
          "a",
          "a",
          "a",
        ],
      ]
    `)
})
it("replays the interrupted answer on the next session request", async () => {
  const rows = []
  for (const at of [5, 6]) {
    const { registry, model } = direct("runAgent", [parts])
    const session = defineAgent({ id: "lead", instructions: "x", ...config }).createSession({ registry })
    const stream = session.stream("hi")
    void stream.result.catch(() => undefined)
    await leave(stream, at, "return", new AbortController())
    await session.run("continue")
    rows.push(model.requests.at(-1)?.messages.filter(m => m.role === "assistant")
      .flatMap(m => m.content.map(b => b.type === "text" ? b.text : b.type)))
    await session.close()
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "a",
      ],
      [
        "ab",
      ],
    ]
  `)
})
