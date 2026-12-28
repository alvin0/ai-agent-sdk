import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { defineTool, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { direct } from "./upgrade-direct-fixture"
import { answer, batch, call, say, type Script } from "./upgrade-fixture"

const reason = { kind: "budget-exhausted", budget: "steps", forcedFinalAnswer: true }
const confirmation = createUserMessage({ source: { kind: "app", producer: "review" }, content: [
  { type: "text", text: "confirm" },
] })

async function review(replies: ConstructorParameters<typeof Script>[0], mode = "", bounds: object = {}) {
  const f = direct(mode === "runAgent" ? "runAgent" : "runTurn", replies)
  const tools = new ToolRegistry()
  const calls: string[] = [], prompts: object[] = []
  for (const name of ["t", "x", "u", "y"]) {
    tools.register(defineTool({ name, description: name, parameters: { type: "object" },
      ...name === "x" || name === "y" ? { budgetExempt: true } : {}, execute() { calls.push(name); return name } }))
  }
  let checks = 0
  const outcome = await f.run({ tools, maxTurns: 1, bounds: { maxSteps: 1, finalizeSteps: 2, ...bounds },
    finalize: { tools: mode === "empty" ? [] : ["t", "x"],
      prompt(input: object) {
        prompts.push(input)
        if (mode === "prompt") throw Error("prompt broke")
        return mode === "skip" ? undefined : confirmation
      },
      confirmed() {
        checks++
        if (mode === "confirmed") throw Error("confirmed broke")
        return mode !== "reject"
      },
    } })
  return { outcome, prompts, calls, checks, requests: f.model.requests,
    dispatched: f.events.filter(e => e.type === "tool-result").map(e => e.dispatched) }
}
const forced = [batch(), answer("forced")]

it.each([
  ["accept", "better", "better", 1],
  ["reject", "better", "forced", 1],
  ["blank", "  ", "forced", 0],
  ["empty", "better", "better", 1],
] as const)("runTurn returns %s review text only after confirmation", async (mode, reply, text, checks) => {
  const r = await review([...forced, answer(reply)], mode)
  expect(r.prompts).toEqual([{ text: "forced", reason }])
  expect(r.requests.map(q => q.toolChoice)).toEqual([undefined, "none", undefined])
  expect(r.requests[2]?.messages.at(-1)).toMatchObject({ content: [say("confirm")], source: confirmation.source })
  expect(r.outcome).toMatchObject({ text, reason, steps: 3, toolCalls: 1 })
  expect(r.checks).toBe(checks)
})

it.each([
  ["listed exempt", ["x"], ["x"], [undefined]],
  ["unlisted exempt", ["y"], [], [false]],
  ["listed ordinary", ["t"], [], [false]],
  ["unlisted ordinary", ["u"], [], [false]],
  ["mixed", ["x", "y", "t", "unknown"], ["x"], [undefined, false, false, false]],
] as const)("runTurn dispatches only eligible review calls in a %s batch", async (_, names, ran, dispatched) => {
  const calls = names.map((name, i) => call("b" + i, name))
  const r = await review([...forced, batch(...calls), answer("better")])
  expect(r.calls).toEqual(["t", ...ran])
  expect(r.dispatched).toEqual([undefined, ...dispatched])
  expect(r.outcome).toMatchObject({ text: "better", reason, steps: 4, toolCalls: 1 })
  expect(r.checks).toBe(1)
})

it.each([
  ["runAgent", {}, "forced", 2],
  ["zero steps", { finalizeSteps: 0 }, "forced", 2],
  ["stop", { onExhausted: "stop" }, "", 1],
  ["skip", {}, "forced", 2],
  ["tight token budget", { maxTotalTokens: 20 }, "forced", 2],
] as const)("%s sends no review request after reaching the limit", async (mode, bounds, text, steps) => {
  const r = await review([...forced, answer("extra")], mode, bounds)
  expect(r.outcome).toMatchObject({ text, steps, toolCalls: 1 })
  expect(r.requests).toHaveLength(steps)
  expect(r.prompts).toEqual(mode === "skip" ? [{ text, reason }] : [])
  expect(r.checks).toBe(0)
})

it.each([1, 2])("runTurn reviews a completed answer only on the last step of %i", async maxSteps => {
  const r = await review([answer("draft"), answer("better")], "", { maxSteps })
  expect(r.prompts).toEqual(maxSteps === 1 ? [{ text: "draft", reason: { kind: "completed" } }] : [])
  expect(r.outcome).toMatchObject({ text: maxSteps === 1 ? "better" : "draft", steps: maxSteps === 1 ? 2 : 1 })
})

it.each(["prompt", "confirmed"])("runTurn propagates a thrown %s error", async mode => {
  await expect(review([...forced, answer("better")], mode)).rejects.toThrow(mode + " broke")
})

it("runTurn stops asking after the allowed review steps", async () => {
  const r = await review([...forced, batch(call("b", "x")), batch(call("c", "x")), answer("late")])
  expect(r.calls).toEqual(["t", "x", "x"])
  expect(r.outcome).toMatchObject({ text: "forced", steps: 4, toolCalls: 1 })
  expect(r.checks).toBe(0)
})

it("runAgent leaves an ordinary last-step answer alone even with a review prompt", async () => {
  const r = await review([answer("draft"), answer("extra")], "runAgent")
  expect(r.outcome).toMatchObject({ text: "draft", steps: 1, reason: { kind: "completed" } })
  expect(r.prompts).toEqual([])
  expect(r.requests).toHaveLength(1)
})

it("runTurn skips review when the last tool call leaves steps for an ordinary answer", async () => {
  const r = await review([batch(), answer("ordinary"), answer("extra")], "", { maxSteps: 5, maxToolCalls: 1 })
  expect(r.prompts).toEqual([])
  expect(r.requests.map(q => q.toolChoice)).toEqual([undefined, undefined])
  expect(r.outcome).toMatchObject({ text: "ordinary", steps: 2, toolCalls: 1, reason: { kind: "completed" } })
})
