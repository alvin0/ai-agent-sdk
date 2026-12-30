import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { answer, fixture } from "./upgrade-fixture"

interface Context {
  canContinue: boolean
  outcome: { text: string; steps: number; toolCalls: number; reason: { kind: string } }
}

async function scenario(kind: string) {
  const calls: unknown[] = []
  function review(name: string, { outcome, canContinue }: Context) {
    const { text, steps, toolCalls, reason } = outcome
    calls.push({ name, text, steps, toolCalls, canContinue, reason })
    if (text !== "first") return
    if (kind === "yield" && name === "before") return { kind: "yield" }
    const target = kind === "before" ? "before" : "end"
    if (name !== target || kind === "pass") return
    const content = [{ type: "text", text: "more" }] as const
    const source = kind === "invalid" ? { kind: "user" } as const : { kind: "app", producer: "review" } as const
    return { kind: "continue", messages: [createUserMessage({ source, content })] }
  }
  const f = await fixture({ replies: [answer("first"), answer("last")],
    def: { maxTurns: kind === "cap" ? 1 : 4 },
    session: { hooks: {
      beforeCompletion: (context: Context) => review("before", context),
      onTurnEnd: (context: Context) => review("end", context),
    } } })
  const outcome = await f.run().then(result => ({ text: result.text }), (error: Error) => ({ error: error.message }))
  const prompts = f.model.requests.map(req => req.messages.filter(msg => msg.role === "user")
    .flatMap(msg => msg.content.flatMap(block => block.type === "text" ? [block.text] : [])))
  return { kind, calls, prompts, ...outcome }
}

async function exercise() {
  const rows = []
  for (const kind of ["pass", "before", "end", "yield", "cap", "invalid"]) rows.push(await scenario(kind))
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "turn_decisions.json"), "utf8"))
it("resolves completion and turn-end decisions with the remaining step budget", async () => {
  expect(await exercise()).toEqual(expected)
})
