import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineTool, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fixture } from "./upgrade-fixture"
import { direct, entries, listen } from "./upgrade-direct-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const config = { provider: "p", model: "gpt-6-luna" }
const watched = "SessionStart SessionEnd UserPromptSubmit PreToolUse PostToolUse PostToolBatch Stop"

async function reuse(entry: typeof entries[number]) {
  const hits: string[] = []
  const lifecycleHooks = listen(watched, (name, input) => {
    hits.push([name + (input.toolName ?? ""), Reflect.get(input, "conversationId"), "runId" in input].join("/"))
  })
  const { session } = await fixture({ session: { lifecycleHooks, conversationId: "trace" } })
  if (!("lifecycle" in session)) throw Error("session must own a lifecycle")
  const scope = session.lifecycle.createScope(new AbortController().signal)
  expect(scope).toBeDefined()
  for (let i = 0; i < 2; i++) {
    const { run } = direct(entry, [batch(), answer()])
    await run({ config, lifecycleScope: scope })
  }
  return hits
}

async function policy(entry: typeof entries[number], deny: boolean) {
  const log: unknown[] = []
  const lifecycleHooks = {
    UserPromptSubmit: [{ handler() { log.push("prompt"); return { updatedPrompt: "checked" } } }],
    PreToolUse: [{ handler() {
      log.push("review")
      return deny ? { decision: "deny" as const, reason: "hold" } : { updatedArgs: { value: 2 } }
    } }],
  }
  const { session } = await fixture({ session: { lifecycleHooks, conversationId: "scope" } })
  if (!("lifecycle" in session)) throw Error("session must own a lifecycle")
  const lifecycleScope = session.lifecycle.createScope(new AbortController().signal)
  const tools = new ToolRegistry()
  tools.register(defineTool({ name: "t", description: "Send", parameters: { type: "object" },
    execute(args) { log.push(args); return 1 } }))
  const { model, run } = direct(entry, [batch(call("a", "t", '{"value":1}')), answer()])
  await run({ config, lifecycleScope, tools })
  const user = model.requests[0]?.messages.find(m => m.role === "user")
  return { log, text: user?.content.flatMap(b => b.type === "text" ? [b.text] : []) }
}

async function budgets(reserve: boolean) {
  const steps: boolean[] = [], reasons: unknown[] = []
  const logger = reserve ? { debug() {}, info() {}, warn() {}, error() {} } : undefined
  const hooks = {
    beforeStep({ logger }: { logger?: object }) { steps.push(Boolean(logger)) },
    onTurnEnd({ outcome }: { outcome: { reason: { kind: string; modelCallId?: string } } }) {
      const reason = outcome.reason
      reasons.push(reason.modelCallId === undefined ? reason : {
        kind: reason.kind, identified: Boolean(reason.modelCallId),
      })
    },
  }
  const first = reserve ? batch() : batch().filter(e => e.type !== "usage")
  const { run } = direct("runTurn", [first, answer()])
  await run({ config, hooks, logger, bounds: { maxTotalTokens: 10, finalReportReserveTokens: 4 } })
  return { steps, reasons }
}

it("reuses an attached lifecycle scope and exposes the candidate reason to the turn hook", async () => {
  const changed = await Promise.all(entries.map(entry => policy(entry, false)))
  const denied = await Promise.all(entries.map(entry => policy(entry, true)))
  const actual = {
    changed, denied, calls: await Promise.all(entries.map(reuse)),
    budgets: [await budgets(true), await budgets(false)],
  }
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "scope_reuse.json"), "utf8"))
  expect(actual).toEqual(expected)
})
