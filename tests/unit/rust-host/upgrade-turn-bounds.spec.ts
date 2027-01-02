import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { it, expect } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { direct } from "./upgrade-direct-fixture"
import { answer, batch, call, tool } from "./upgrade-fixture"

async function review(mode: string) {
  const f = direct("runTurn", [batch(), answer("draft"), batch(call("b", "x")), answer("final")])
  const tools = new ToolRegistry()
  tools.register(tool())
  tools.register({ ...tool(undefined, "x"), budgetExempt: true })
  const prompts: object[] = []
  let checks = 0
  const outcome = await f.run({
    tools, bounds: { maxSteps: 1, finalizeSteps: 2 },
    finalize: {
      tools: mode === "exclude" ? [] : ["x"],
      prompt(input: object) {
        prompts.push(input)
        if (mode === "skip") return
        return createUserMessage({ source: { kind: "app", producer: "review" },
          content: [{ type: "text", text: "confirm" }] })
      },
      confirmed() { checks++; return mode !== "reject" },
    },
  })
  const { text, steps, toolCalls } = outcome as unknown as { text: string; steps: number; toolCalls: number }
  const dispatched = f.events.filter(e => e.type === "tool-result").map(e => e.dispatched !== false)
  return { dispatched, mode, prompts, checks, text, steps, toolCalls }
}

async function reminders(toolBudgetRemindAt: number[]) {
  const f = direct("runTurn", [batch(), batch(call("b", "t", '{"n":1}')), answer()])
  await f.run({ bounds: { maxToolCalls: 4, toolBudgetRemindAt, maxSteps: "auto", maxTotalTokens: "auto" } })
  return f.model.requests.map(request => request.messages.flatMap(message => message.content
    .flatMap(block => block.type === "text" && block.text !== "hi" ? [block.text] : [])))
}

it("reviews only eligible answers and customizes the remaining tool thresholds", async () => {
  const reviews = []
  for (const mode of ["accept", "exclude", "skip", "reject"]) reviews.push(await review(mode))
  const data = { reviews, custom: await reminders([2, 2, 9]), quiet: await reminders([]) }
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  expect(data).toEqual(JSON.parse(readFileSync(join(dirname(parity), "turn_bounds.json"), "utf8")))
})
