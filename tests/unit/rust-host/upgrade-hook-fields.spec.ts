import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage, defineAgent, ModelRegistry, type ProviderRequestId } from "@alvin0/ai-agent-sdk-core"
import { AgentTeam, defineHooks } from "@alvin0/ai-agent-sdk-core/agent"
import { fixture, Script } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"

function message(text: string) {
  return createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text }] })
}

async function projection() {
  const hooks = { beforeStep() {
    return { kind: "proceed" as const, messages: [message("replacement")], prepend: [message("prefix")] }
  } }
  const f = await fixture({ session: { hooks } })
  await f.run("original")
  return f.model.requests.map(r => r.messages.filter(m => m.role === "user")
    .flatMap(m => m.content.flatMap(block => block.type === "text" ? [block.text] : [])))
}

async function failure(name?: string) {
  const lifecycleHooks = {
    UserPromptSubmit: [{ id: name, onFailure: "block" as const, handler() { throw Error("application") } }],
  }
  const f = await fixture({ session: { lifecycleHooks } })
  return f.run().then(result => result.text, (error: Error) => error.message)
}

async function failedTurn() {
  const failures: unknown[] = []
  const hooks = { onTurnEnd(input: { outcome: { reason: unknown } }) {
    failures.push(input.outcome.reason)
    return { kind: "end" as const }
  } }
  const failure = { message: "unavailable", code: "SERVER", status: 503, providerRetryAfterMs: 400,
    requestId: "req" as ProviderRequestId }
  const f = await fixture({ session: { hooks }, replies: [[{ type: "finish", reason: { kind: "error", failure } }]] })
  await f.run()
  return { failures }
}

async function worker() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new Script([]))
  const team = new AgentTeam({ id: "desk" })
  const agent = defineAgent({ id: "author", provider: "offline", model: "gpt-6-luna",
    instructions: "Answer.", compaction: false, mode: "basic" })
  const handler = () => ({ systemMessage: "notice" })
  const lifecycleHooks = {
    SubagentStart: [{ handler }], SubagentStop: [{ handler }], UserPromptSubmit: [{ handler }], Stop: [{ handler }],
  }
  expect(defineHooks(lifecycleHooks)).toBe(lifecycleHooks)
  const session = agent.createSession({ registry, conversationId: "review", lifecycleHooks,
    team: { name: "reader", team, tools: false, role: "peer", agentType: "reviewer", lifecycleTask: "Review." } })
  const events = []
  try {
    for await (const event of session.stream("check")) {
      if (event.type !== "hook-system-message") continue
      const { type, message, runId, conversationId, agentId, agentType, turn, step, hookEventName } = event
      events.push({ type, message, runId: Boolean(runId), conversationId, agentId, agentType,
        turn, step, hookEventName })
    }
    return events
  } finally {
    await session.close()
    await team.dispose()
  }
}

it("names failed handlers, combines projection with prepend, and identifies worker notices", async () => {
  const actual = { projection: await projection(), failures: [await failure(), await failure("guard")],
    notices: await worker(), terminal: await failedTurn() }
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "hook_fields.json"), "utf8"))
  expect(actual).toEqual(expected)
})
