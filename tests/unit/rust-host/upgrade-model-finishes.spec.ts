import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage, defineAgent, ModelRegistry, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import {
  ContextCompactor, createManagedAgentTeam, History, resolveCompactionConfig,
} from "@alvin0/ai-agent-sdk-core/agent"
import { direct } from "./upgrade-direct-fixture"
import { Script, usage } from "./upgrade-fixture"

const chunks: StreamChunk[] = [
  { type: "block-end", index: 0, block: { type: "text", text: "retained" } },
  { type: "usage", usage },
  { type: "finish", reason: { kind: "stop" }, replayState: { response: { protocol: "fixture" } } },
]
const settings = { provider: "p", model: "gpt-6-luna" }
const compaction = { auto: false, retainTokens: 10, maxInputTokens: 500 }
const define = (id: string) => defineAgent({ id, instructions: "Check", ...settings, compaction })

function journal() {
  const history = new History()
  for (const text of ["remember this ".repeat(200), "again ".repeat(120), "keep me"]) {
    history.append({ kind: "user", message: createUserMessage({ source: { kind: "user" },
      content: [{ type: "text", text }] }) })
  }
  return history
}

async function members(registry: ModelRegistry) {
  const team = createManagedAgentTeam({ registry, lead: define("lead"), workerTemplate: define("worker"),
    delegationMode: "proactive", progressiveToolDisclosure: false })
  try {
    await team.spawn({ name: "member", task: "read", context: "fresh" })
    const worker = await team.awaitWorker("member")
    const lead = await team.run("reply")
    return [worker?.succeeded, worker?.text, lead.text]
  } finally { await team.dispose() }
}

async function exercise() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script(Array.from({ length: 4 }, () => chunks)))
  const session = define("agent").createSession({ registry, history: journal() })
  const history = journal()
  const compactor = new ContextCompactor({
    registry, config: () => settings, policy: resolveCompactionConfig(compaction),
    history: () => history, system: () => "Check", tools: () => [],
  })
  try {
    const outcome = await direct("runAgent", [chunks]).run({ config: settings })
    return { direct: Reflect.get(outcome ?? {}, "text"), team: await members(registry),
      summary: (await session.compact())?.summary, standalone: (await compactor.compactNow())?.summary }
  } finally { await session.close() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "finishes.json"), "utf8"))

it("accepts a replay-bearing finish on direct, team, session and standalone summary paths", async () => {
  expect(await exercise()).toEqual(expected)
})
