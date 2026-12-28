import { expect, it } from "vitest"
import { answer, fail } from "./upgrade-fixture"
import { act, ask, batch, call, sleep, tell, type Story } from "./upgrade-story-fixture"

type Input = Record<string, unknown>
const subject = (i: Input) => String(i.prompt ?? i.toolCallId ?? i.notificationType ?? i.reason ?? "")
const heard = (story: Story, ...names: string[]) => Object.fromEntries(names.map(name => [name, [{
  handler: (input: Input) => { story.log.push(name + " " + subject(input)) },
}]]))
const beforeStep = (story: Story) => (c: { step: number }) => {
  story.log.push("beforeStep " + String(c.step))
  return { kind: "proceed" }
}
const rewrites = (story: Story) => [{ name: "rewrites", rewritesArguments: () => true,
  before: (c: { callId: string }, next: () => unknown) => {
    story.log.push("before " + c.callId)
    return next()
  } }]

it("reviews a prompt that came beside the tools behind beforeStep", async () => {
  const told = await tell({ show: /^tool-result/, replies: [batch(call("a"))],
    session: story => ({ hooks: { beforeStep: beforeStep(story) }, lifecycleHooks: heard(story, "UserPromptSubmit") }),
    on: { "tool-result": story => story.inject("beside the tools") } })
  expect(told).toMatchInlineSnapshot(`
    {
      "events": [
        "tool-result a",
      ],
      "history": [
        "user: hi",
        "assistant: call a",
        "user: result a",
        "user: beside the tools",
        "assistant: ok",
      ],
      "log": [
        "UserPromptSubmit hi",
        "beforeStep 1",
        "request with 2",
        "beforeStep 2",
        "UserPromptSubmit beside the tools",
        "done completed",
      ],
    }
  `)
})

it("reviews a prompt that continues the turn before beforeStep", async () => {
  const told = await tell({ show: /^step-end/, replies: [answer("first"), answer("second")],
    session: story => ({ hooks: { beforeStep: beforeStep(story) }, lifecycleHooks: heard(story, "UserPromptSubmit") }),
    on: { "text-delta": story => story.inject("during the answer") } })
  expect(told).toMatchInlineSnapshot(`
    {
      "events": [
        "step-end",
        "step-end",
      ],
      "history": [
        "user: hi",
        "assistant: first",
        "user: during the answer",
        "assistant: second",
      ],
      "log": [
        "UserPromptSubmit hi",
        "beforeStep 1",
        "request with 2",
        "UserPromptSubmit during the answer",
        "beforeStep 2",
        "request with 4",
        "done completed",
      ],
    }
  `)
})

it("keeps a message from a slow beforeStep behind the next answer", async () => {
  let continued = false
  const told = await tell({ show: /^(step|assistant-message)/, replies: [answer("one"), answer("two"), answer("three")],
    session: story => ({ hooks: {
      beforeCompletion() {
        if (continued) return
        continued = true
        return { kind: "continue", messages: [{ id: "more", role: "user", content: [{ type: "text", text: "more" }],
          source: { kind: "app", producer: "test" } }] }
      },
      async beforeStep(c: { step: number }) {
        if (c.step > 1 && !story.log.includes("injected")) {
          story.log.push("injected")
          story.inject("late")
          await sleep(3)
        }
        return { kind: "proceed" }
      },
    } }) })
  expect(told).toMatchInlineSnapshot(`
    {
      "events": [
        "step-start",
        "step-end",
        "assistant-message",
        "step-start",
        "step-end",
        "assistant-message",
        "step-start",
        "step-end",
        "assistant-message",
      ],
      "history": [
        "user: hi",
        "assistant: one",
        "user: more",
        "assistant: two",
        "user: late",
        "user: 2 work steps remain. Finish essential ve",
        "assistant: three",
      ],
      "log": [
        "request with 2",
        "injected",
        "request with 4",
        "request with 7",
        "done completed",
      ],
    }
  `)
})

it("prepares refused calls in order when arguments can change", async () => {
  const told = await tell({ show: /^tool/, def: { maxToolCalls: 1, tools: [act("t"), act("u")] },
    replies: [batch(call("a", "u"), call("b", "t"), call("c", "nope"), call("d", "u", "{"))],
    session: story => ({ interceptors: rewrites(story) }) })
  expect(told).toMatchInlineSnapshot(`
    {
      "events": [
        "tool-call a",
        "tool-result a",
        "tool-call b",
        "tool-result b",
        "tool-call c",
        "tool-result c",
        "tool-call d",
        "tool-result d",
      ],
      "history": [
        "user: hi",
        "assistant: call a, call b, call c, call d",
        "user: result a",
        "user: result b",
        "user: result c",
        "user: result d",
        "assistant: ok",
      ],
      "log": [
        "request with 2",
        "before a",
        "done budget-exhausted",
      ],
    }
  `)
})

it("tells a refused call while the call beside it still runs", async () => {
  const done: string[] = []
  const told = await tell({ show: /^tool/, def: { tools: [act("slow", 25, () => done.push("slow")), act("quick")] },
    replies: [batch(call("a", "quick"), call("b", "nope"), call("c", "slow"))],
    on: { "tool-result b UNKNOWN_TOOL": story => { story.log.push("done: " + done.join()) } } })
  expect(told).toMatchInlineSnapshot(`
    {
      "events": [
        "tool-call a",
        "tool-result a",
        "tool-call b",
        "tool-result b UNKNOWN_TOOL",
        "tool-call c",
        "tool-result c",
      ],
      "history": [
        "user: hi",
        "assistant: call a, call b, call c",
        "user: result a",
        "user: failed b",
        "user: result c",
        "assistant: ok",
      ],
      "log": [
        "request with 2",
        "done: ",
        "done completed",
      ],
    }
  `)
})

it("runs the failure hook of a question that nobody could answer", async () => {
  const told = await tell({ show: /^(tool|user-input)/, def: { mode: "deep-human-in-loop" }, replies: [batch(ask())],
    session: story => ({ lifecycleHooks: heard(story, "PostToolUse", "PostToolUseFailure", "Notification"),
      userInput: { async request() { throw Error("no person") } } }) })
  expect({ calls: told.log.slice(0, 3), events: told.events.slice(0, 4) }).toMatchInlineSnapshot(`
    {
      "calls": [
        "request with 2",
        "Notification user-input-requested",
        "PostToolUseFailure q",
      ],
      "events": [
        "tool-call q",
        "user-input-request",
        "tool-result q TOOL_FAILED",
      ],
    }
  `)
})

it("stops at the notification of a question", async () => {
  const told = await tell({ show: /^(tool|user-input|turn-end)/, def: { mode: "deep-human-in-loop" },
    replies: [batch(ask())],
    session: story => ({ userInput: { async request() {
      await sleep(3)
      return "abort"
    } }, lifecycleHooks: { ...heard(story, "PermissionDenied"),
      Notification: [{ handler: () => ({ continue: false, stopReason: "halt" }) }] } }) })
  expect(told).toMatchInlineSnapshot(`
    {
      "events": [
        "tool-call q",
        "tool-result q LIFECYCLE_HOOK_STOP",
      ],
      "history": [
        "user: hi",
        "assistant: call q",
        "user: failed q",
      ],
      "log": [
        "request with 2",
        "threw halt",
      ],
    }
  `)
})

it("shows the last events before a slow SessionEnd handler", async () => {
  const told = await tell({ show: /^(step|turn|agent)-end/, how: "stream",
    replies: [fail()],
    session: story => ({ lifecycleHooks: { SessionEnd: [{ async handler() {
      await sleep(5)
      story.log.push("SessionEnd behind " + String(story.events.at(-1)))
    } }] } }) })
  expect(told).toMatchInlineSnapshot(`
    {
      "events": [
        "step-end",
        "turn-end",
        "agent-end",
      ],
      "history": [
        "user: hi",
      ],
      "log": [
        "request with 2",
        "SessionEnd behind agent-end",
        "done error",
      ],
    }
  `)
})
