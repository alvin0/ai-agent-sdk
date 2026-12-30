import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  applyModelContextPolicy, createModelContextPolicy, type ProviderCatalogModel,
} from "@alvin0/ai-agent-sdk-provider-http"

const id = "gpt-6-luna"
const model = { id, name: "Test", provider: "openai" }
const technical = { contextWindow: 2000, defaultContextWindow: 1500, maxContextWindow: 8000 }
const policy = { defaultContextWindow: 3000, maxContextWindow: 7000, standardPriceInputTokens: 4000 }

function attempt(configured: ProviderCatalogModel, override?: number) {
  try {
    return applyModelContextPolicy({ ...model, context: technical }, policy, configured, override)
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { name: error.name, message: error.message }
  }
}

function exercise() {
  const declaration = { ...policy }
  const configured = { id, contextWindow: 6500 }
  const captured = createModelContextPolicy({ [id]: declaration }, [configured], 4100)
  configured.contextWindow = declaration.defaultContextWindow = 2
  return [
    applyModelContextPolicy(model, undefined),
    applyModelContextPolicy({ ...model, context: technical }, undefined),
    applyModelContextPolicy({ ...model, context: { maxContextWindow: 8000 } }, undefined),
    attempt({ id }),
    attempt({ id }, 4000),
    attempt({ id }, 4001),
    attempt({ id, contextWindow: 5000, maxContextWindow: 6000, defaultContextWindow: 3500 }, 4100),
    attempt({ id, contextWindow: 5000, maxContextWindow: 9000, standardPriceInputTokens: 5000 }),
    attempt({ id, contextWindow: 0 }),
    attempt({ id, defaultContextWindow: 0 }),
    attempt({ id, maxContextWindow: 0 }),
    attempt({ id, standardPriceInputTokens: 0 }),
    attempt({ id, contextWindow: 7001 }),
    attempt({ id, defaultContextWindow: 7001 }, 1000),
    captured(model),
    captured({ ...model, id: "other" }),
  ]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "windows.json"), "utf8"))
it("resolves model, provider and configured context values in order", () => expect(exercise()).toEqual(expected))
