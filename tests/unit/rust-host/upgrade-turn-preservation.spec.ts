import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import type { AgentSession } from "@alvin0/ai-agent-sdk-core/agent"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { defineTool } from "@alvin0/ai-agent-sdk-core/tools"
import { answer, batch, call, fixture } from "./upgrade-fixture"

async function program(mode: string) {
  const submitted: string[] = []
  const child = defineTool({ name: "submit", description: "submit", parameters: { type: "object" },
    async execute(_, ctx) {
      submitted.push("done")
      ctx.concludeTurn()
      return 7
    } })
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
    await bridge.call("submit", {})
    if (mode === "throw") throw Error("after submit")
    if (mode === "error") return { logs: [], error: { code: "GUEST", message: "after submit" } }
    return { logs: [], result: "ok" }
  } } })
  const f = await fixture({ def: { tools: [child, code] },
    replies: [batch(call("a", code.name, '{"code":"go"}')), answer("extra")],
    session: { experimentalPrograms: [{ tool: code.name, allow: ["submit"], maxCalls: 3 }] } })
  const reply = await f.run()
  if (!("outcome" in reply)) throw Error("missing outcome")
  const { outcome } = reply
  const results = f.events.filter(e => e.type === "tool-result")
    .map(e => [e.result?.error?.code ?? null, Reflect.get(e.result!, "concludesTurn") ?? null])
  return { submitted, requests: f.model.requests.length, reason: outcome.reason, calls: outcome.toolCalls, results }
}

const long = "one two three four five six seven eight nine ten ".repeat(60)

async function changed(target: number) {
  const replies = [answer(long), answer(long), answer(long), () => {
    const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "changed" }] })
    session.history.append({ kind: "user", message }, { op: "replace", from: target, to: target })
    return answer("short summary")
  }, answer("later")]
  const { run, session: local } = await fixture({ replies,
    def: { compaction: { maxInputTokens: 100000, retainTokens: 10 } } })
  const session = local as AgentSession
  for (let i = 0; i < 3; i++) await run(long)
  const summary = await session.compact().then(result => result?.summary ?? null, error => String(error))
  const entries = session.history.entries().slice(6).map(row => row.event.kind)
  const after = await run("again").then(result => result.text, error => String(error))
  const closed = await session.close().then(() => true, error => String(error))
  return { target, summary, entries, after, closed }
}

async function automatic(target: number) {
  const replies = [answer("first"), () => {
    const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "changed" }] })
    session.history.append({ kind: "user", message }, { op: "replace", from: target, to: target })
    return answer("short summary")
  }, answer("later")]
  const { run, session: local } = await fixture({ replies,
    def: { compaction: { auto: true, retainTokens: 20, maxInputTokens: 1000 } } })
  const session = local as AgentSession
  await run(long.repeat(3))
  const after = await run("two").then(result => result.text, error => String(error))
  const entries = session.history.entries().slice(2).map(row => row.event.kind)
  const closed = await session.close().then(() => true, error => String(error))
  return { target, entries, after, closed }
}

async function direct(mode: string) {
  let previous: (() => void) | undefined
  const submit = defineTool({ name: "submit", description: "submit", parameters: { type: "object" },
    async execute(_, ctx) {
      if (mode === "late") {
        previous?.()
        previous = ctx.concludeTurn
      } else {
        ctx.concludeTurn()
        ctx.concludeTurn()
        if (mode === "failure") throw Error("submission failed")
      }
      return 7
    } })
  const calls = mode === "late" ? [call("a", "submit"), call("b", "submit")] : [call("a", "submit")]
  const f = await fixture({ def: { tools: [submit] }, replies: [batch(...calls), answer("extra")] })
  const reply = await f.run()
  if (!("outcome" in reply)) throw Error("missing outcome")
  return { mode, requests: f.model.requests.length, reason: reply.outcome.reason }
}

async function sample() {
  return { direct: await Promise.all(["done", "failure", "late"].map(direct)),
    success: await program("ok"), thrown: await program("throw"), error: await program("error"),
    late: await changed(6), early: await changed(1), autoLate: await automatic(3), autoEarly: await automatic(1) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("retains a child's end decision and checks the selected rows again after a summary", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "turn_preservation.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
