import { expect, it } from "vitest"
import { runAgent, runTurn } from "@alvin0/ai-agent-sdk-core/agent"
import { direct, entries } from "./upgrade-direct-fixture"
import { fixture } from "./upgrade-fixture"

// Node 22 exposes the symbol but omits the method on native async generators (including 0.1.19).
// Both Rust bindings supply the method themselves, even on that host.
async function dispose(iterator: AsyncGenerator<unknown, unknown>) {
  const ordinary = (async function* () { yield 1 })()
  if (process.env.SDK_TEST_RUST_BACKEND) expect(typeof iterator[Symbol.asyncDispose]).toBe("function")
  if (typeof iterator[Symbol.asyncDispose] === "function") {
    await iterator[Symbol.asyncDispose]()
    return
  }
  expect(ordinary[Symbol.asyncDispose]).toBeUndefined()
  expect(iterator[Symbol.asyncDispose]).toBeUndefined()
  await iterator.return(undefined)
}

async function exercise(start: boolean, action: "return" | "throw" | "dispose") {
  const { session } = await fixture()
  const handle = session.stream("hi")
  const result = handle.result.then(reply => reply.text, (error: Error) => error.message)
  const it = handle[Symbol.asyncIterator]() as AsyncGenerator<unknown, unknown>
  const pending = start ? [it.next(), it.next()] : []
  const reason = Error("stop")
  let outcome: unknown
  if (action === "throw") {
    outcome = await it.throw(reason).catch((error: unknown) => error === reason)
  } else if (action === "return") {
    outcome = await it.return(Promise.resolve(23))
  } else {
    await dispose(it)
  }
  const read = (await Promise.all(pending)).map(item => (item.value as { type: string }).type)
  return [Object.prototype.toString.call(it), read, outcome, await it.next(), await result]
}

it("queues next, return and throw in call order and adopts the return value", async () => {
  expect([await exercise(false, "return"), await exercise(true, "return"),
    await exercise(false, "throw"), await exercise(true, "throw")]).toMatchInlineSnapshot(`
      [
        [
          "[object AsyncGenerator]",
          [],
          {
            "done": true,
            "value": 23,
          },
          {
            "done": true,
            "value": undefined,
          },
          "ok",
        ],
        [
          "[object AsyncGenerator]",
          [
            "agent-start",
            "span-start",
          ],
          {
            "done": true,
            "value": 23,
          },
          {
            "done": true,
            "value": undefined,
          },
          "agent event consumer stopped",
        ],
        [
          "[object AsyncGenerator]",
          [],
          true,
          {
            "done": true,
            "value": undefined,
          },
          "ok",
        ],
        [
          "[object AsyncGenerator]",
          [
            "agent-start",
            "span-start",
          ],
          true,
          {
            "done": true,
            "value": undefined,
          },
          "agent event consumer stopped",
        ],
      ]
    `)
})

it.runIf(Symbol.asyncDispose !== undefined)("disposes an unopened and a reading generator", async () => {
  expect([await exercise(false, "dispose"), await exercise(true, "dispose")]).toMatchInlineSnapshot(`
    [
      [
        "[object AsyncGenerator]",
        [],
        undefined,
        {
          "done": true,
          "value": undefined,
        },
        "ok",
      ],
      [
        "[object AsyncGenerator]",
        [
          "agent-start",
          "span-start",
        ],
        undefined,
        {
          "done": true,
          "value": undefined,
        },
        "agent event consumer stopped",
      ],
    ]
  `)
})

it("keeps reads behind a throw while earlier reads are pending", async () => {
  const orders = []
  for (const entry of entries) {
    const { registry, history } = direct(entry)
    const stream = (entry === "runTurn" ? runTurn : runAgent)({
      registry, history, config: { provider: "p", model: "gpt-6-luna" },
    })
    const iterator = stream[Symbol.asyncIterator]()
    const reason = new Error("stop")
    const order: string[] = []
    const record = (v: IteratorResult<{ type: string }>) => order.push(v.done ? "done" : v.value.type)
    await Promise.all([
      iterator.next().then(record),
      iterator.next().then(record),
      iterator.throw!(reason).then(record, e => order.push(e === reason ? "stop" : "other")),
      iterator.next().then(record),
    ])
    orders.push(order)
  }
  expect(orders).toMatchInlineSnapshot(`
    [
      [
        "span-start",
        "turn-start",
        "stop",
        "done",
      ],
      [
        "agent-start",
        "span-start",
        "stop",
        "done",
      ],
    ]
  `)
})
