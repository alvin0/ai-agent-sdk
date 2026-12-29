import { expect, it } from "vitest"
import { ModelRegistry, defineAgent } from "@alvin0/ai-agent-sdk-core"
import { Script, answer } from "./upgrade-fixture"

function fixture(order: string[]) {
  const registry = new ModelRegistry()
  const model = new Script([() => { order.push("model"); return answer() }])
  registry.registerAdapter(["p"], model)
  const agent = defineAgent({ id: "launch", provider: "p", model: "gpt-6-luna", instructions: "Test",
    compaction: false })
  return agent.createSession({ registry, hooks: {
    beforeStep() {
      order.push("hook")
      queueMicrotask(() => order.push("after hook"))
      return { kind: "proceed" }
    },
  } })
}

async function launch(observed: boolean) {
  const order: string[] = []
  const session = fixture(order)
  const signal = new AbortController().signal
  const observer = (event: { type: string }) => {
    if (event.type === "agent-start" || event.type === "agent-end") {
      order.push(event.type)
      queueMicrotask(() => order.push("after " + event.type))
    }
  }
  const result = session.run("first", observed ? { onEvent: observer, signal } : {})
  order.push("returned " + session.isRunning)
  const overlap = session.run("second").then(() => "unexpected", (error: Error) => {
    order.push("busy")
    return [error.name, error.message]
  })
  queueMicrotask(() => order.push("outside"))
  const text = (await result).text
  order.push("result " + session.isRunning)
  await session.whenIdle()
  order.push("idle " + session.isRunning)
  await session.close()
  return { order, text, refusal: await overlap }
}

it("retains launch, busy rejection and observer turns on both session paths", async () => {
  expect([await launch(false), await launch(true)]).toMatchInlineSnapshot(`
    [
      {
        "order": [
          "returned true",
          "busy",
          "outside",
          "hook",
          "after hook",
          "model",
          "result false",
          "idle false",
        ],
        "refusal": [
          "Error",
          "agent session 'launch' is already running",
        ],
        "text": "ok",
      },
      {
        "order": [
          "returned true",
          "busy",
          "outside",
          "agent-start",
          "after agent-start",
          "hook",
          "after hook",
          "model",
          "agent-end",
          "after agent-end",
          "result false",
          "idle false",
        ],
        "refusal": [
          "Error",
          "agent session 'launch' is already running",
        ],
        "text": "ok",
      },
    ]
  `)
})

it("delivers the full stream before the consumer observes its result and can reuse the session", async () => {
  const order: string[] = []
  const session = fixture(order)
  const handle = session.stream("first")
  order.push("returned " + session.isRunning)
  queueMicrotask(() => order.push("outside"))
  for await (const event of handle) {
    if (event.type === "agent-start" || event.type === "agent-end") order.push(event.type)
  }
  order.push("exhausted", (await handle.result).text)
  await session.whenIdle()
  order.push("idle " + session.isRunning)
  order.push((await session.run("next")).text)
  await session.close()
  expect(order).toMatchInlineSnapshot(`
    [
      "returned true",
      "outside",
      "agent-start",
      "hook",
      "after hook",
      "model",
      "agent-end",
      "exhausted",
      "ok",
      "idle false",
      "hook",
      "after hook",
      "ok",
    ]
  `)
})
