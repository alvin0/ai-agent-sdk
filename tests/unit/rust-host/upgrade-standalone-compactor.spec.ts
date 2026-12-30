import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { it, expect } from "vitest"
import { COMPACTION_INSTRUCTION, createUserMessage, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import {
  ContextCompactor, type ContextCompactorOptions, History, resolveCompactionConfig, selectCompactablePrefix,
} from "@alvin0/ai-agent-sdk-core/agent"
import { answer, Script } from "./upgrade-fixture"

function user(text: string) {
  return createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text }] })
}

async function exercise(pinned: boolean, block: boolean, custom = false) {
  const registry = new ModelRegistry()
  const effects: string[] = []
  const model = new Script([() => {
    effects.push("summary")
    return answer("Keep the original goal.")
  }])
  registry.registerAdapter(["p"], model)
  const history = new History()
  for (const text of ["remember this ".repeat(200), "again ".repeat(120), "keep me"]) {
    history.append({ kind: "user", message: user(text) })
  }
  const pins = pinned ? [user("fixed one"), user("fixed two")] : []
  const selections = [0, 1, 64, 100000].map(tokens =>
    selectCompactablePrefix(history.surface(), tokens).map(({ seq }) => seq))
  // The scope constructor is private to the binding. Supply the two callbacks used by the compactor.
  const lifecycle = { async fire(name: string) {
    effects.push(name)
    if (custom && name === "PreCompact") return { customInstructions: "Keep paths." }
    return block && name === "PreCompact" ? { decision: "block" } : undefined
  }, assertRunning() {} } as unknown as ReturnType<NonNullable<ContextCompactorOptions["lifecycle"]>>
  const policy = resolveCompactionConfig({ auto: true, maxInputTokens: 500, retainTokens: 10,
    maxOverflowRetries: 1, compactionRetries: 0 })
  const compactor = new ContextCompactor({
    registry, config: () => ({ provider: "p", model: "gpt-6-luna" }), lifecycle: () => lifecycle,
    policy, history: () => history, pinnedMessages: () => pins, system: () => "Keep constraints.", tools: () => [],
  })
  const result = await compactor.compactNow()
  const { compactionId: _id, ...fields } = result ?? { compactionId: "" }
  const entries = history.entries().map(({ event }) => event.kind)
  const surface = history.surface().map(({ seq }) => seq)
  const requests = model.requests.map(request => ({ system: request.system, maxTokens: request.maxTokens,
    messages: request.messages.map(({ role, content }) => ({ role, content })) }))
  return { pinned, block, custom, selections, effects, entries, surface, requests, result: result && fields }
}

async function record() {
  return { instruction: COMPACTION_INSTRUCTION, cases: [
    await exercise(false, false), await exercise(true, false), await exercise(true, true),
    await exercise(true, false, true),
  ] }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "standalone.json"), "utf8"))

it("selects only unpinned history and honors a pre-compaction block", async () => {
  expect(await record()).toEqual(expected)
})
