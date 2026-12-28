import { expect, it } from "vitest"
import { fixedUserInputBroker } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call, fail, fixture } from "./upgrade-fixture"
import { direct, question } from "./upgrade-direct-fixture"

it("gives tool batch and request failure hooks writable records", async () => {
  const log: boolean[] = []
  const hooks = {
    afterToolBatch(calls: object[]) {
      log.push(Reflect.set(calls, "extra", 1), Reflect.set(calls[0]!, "extra", 1))
    },
    onRequestError({ failure }: { failure: object }) {
      log.push(Reflect.set(failure, "extra", 1))
      return "fail"
    },
  }
  await direct("runTurn", [batch(), fail()]).run({ hooks })
  expect(log).toMatchInlineSnapshot(`
    [
      true,
      true,
      true,
    ]
  `)
})

it("keeps a question list immutable on a writable broker request", async () => {
  const log: boolean[] = []
  const userInput = fixedUserInputBroker(input => {
    log.push(Reflect.set(input, "extra", 1), Reflect.set(input.questions, "extra", 1),
      Reflect.set(input.questions[0]!, "extra", 1))
    return { answers: { q: { answers: ["A"] } } }
  })
  const f = direct("runAgent", [batch(call("question", "request_user_input", JSON.stringify(question)))])
  await f.run({ mode: "deep-human-in-loop", userInput, maxTurns: 1 })
  expect(log).toMatchInlineSnapshot(`
    [
      true,
      false,
      false,
    ]
  `)
})

it("protects a session's assistant message and tool result from observer edits", async () => {
  const log: string[] = []
  const f = await fixture({
    replies: [batch()],
    event(e) {
      if (e.type === "tool-result" || e.type === "assistant-message") {
        const data = (e as unknown as { message?: object; result: object })
        log.push([e.type, Reflect.set(e, "extra", 1), Reflect.set(data.message ?? data.result, "extra", 1)].join("/"))
      }
    },
  })
  await f.run()
  expect(log).toMatchInlineSnapshot(`
    [
      "assistant-message/false/false",
      "tool-result/false/false",
      "assistant-message/false/false",
    ]
  `)
})
