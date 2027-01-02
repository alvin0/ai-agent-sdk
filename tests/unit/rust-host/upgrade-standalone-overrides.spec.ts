import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { it, expect } from "vitest"
import { createUserMessage, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { ContextCompactor, History, resolveCompactionConfig } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, Script } from "./upgrade-fixture"

function journal() {
  const history = new History()
  for (const text of ["remember this ".repeat(200), "again ".repeat(120), "keep me"]) {
    const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text }] })
    history.append({ kind: "user", message })
  }
  return history
}

async function exercise() {
  const registry = new ModelRegistry()
  const models = [new Script([answer("done"), answer("done")]), new Script([answer("done")])]
  registry.registerAdapter(["p"], models[0]!)
  registry.registerAdapter(["q"], models[1]!)
  let history = journal()
  let alternate = false
  const compactor = new ContextCompactor({
    config: () => alternate
      ? { provider: "q", model: "alternative", maxTokens: 30000 }
      : { provider: "p", model: "original", maxTokens: 128 },
    registry, history: () => history, system: () => alternate ? "Alternate instructions" : "Original instructions",
    tools: () => alternate ? [{ name: "clock", description: "time", parameters: { type: "object" } }] : [],
    policy: resolveCompactionConfig({ auto: true, retainTokens: 10, compactionRetries: 0 }),
  })
  const summaries = []
  for (const useAlternate of [false, true, false]) {
    alternate = useAlternate
    history = journal()
    const result = await compactor.compactNow()
    const { compactionId: _id, ...record } = result ?? { compactionId: "" }
    summaries.push(record)
  }
  return { summaries, calls: models.map(adapter => adapter.requests.map(request => ({
    provider: request.provider, model: request.model, system: request.system,
    tools: request.tools, maxTokens: request.maxTokens,
  }))) }
}

class Summary extends Script {
  override async resolveModel(provider: string, id: string) {
    const info = await super.resolveModel(provider, id)
    return { ...info, maxOutputTokens: 17 }
  }
}

async function budgets() {
  const registry = new ModelRegistry()
  const primary = new Script([])
  registry.registerAdapter(["p"], primary)
  const summary = new Summary([])
  registry.registerAdapter(["s"], summary)
  let history = journal()
  let maxTokens = 128
  const compactor = new ContextCompactor({
    config: () => ({ provider: "p", model: "original", maxTokens }),
    registry, history: () => history, system: () => "", tools: () => [],
    policy: resolveCompactionConfig({ retainTokens: 10, summarizationProvider: "s", summarizationModel: "short" }),
  })
  const thresholds = []
  for (const limit of [128, 128, 30000, 128]) {
    maxTokens = limit
    history = journal()
    thresholds.push((await compactor.compactNow())?.thresholdTokens)
  }
  return { thresholds, lookups: primary.resolves, limits: summary.requests.map(item => item.maxTokens) }
}

it("uses the current provider, model, reserve, system and tools for a standalone checkpoint", async () => {
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "standalone_overrides.json"), "utf8"))
  expect({ overrides: await exercise(), budgets: await budgets() }).toEqual(expected)
})
