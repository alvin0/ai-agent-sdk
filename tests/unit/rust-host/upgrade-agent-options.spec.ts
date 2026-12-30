import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions } from "@alvin0/ai-agent-sdk-core"
import { Script, answer, tool } from "./upgrade-fixture"

const search = {
  type: "native", name: "web-search", allowedDomains: ["example.org"], searchContextSize: "low",
  userLocation: { city: "Tokyo", country: "JP", timezone: "Asia/Tokyo" },
  searchContentTypes: ["text", "image"], maxUses: 3,
} as const
const image = {
  type: "native", name: "image-generation", quality: "medium", size: "1536x1024",
  format: "webp", background: "transparent", partialImages: 2,
} as const
const outputFormat = {
  type: "json_schema", name: "answer", schema: { type: "object", required: ["done"],
    properties: { done: { type: "boolean" } }, additionalProperties: false },
} as const
const configured = {
  name: "Runner", description: "description", effort: "high", maxTokens: 699, contextWindow: 12000,
  maxTurns: 5, maxToolCalls: 7, commentary: "off", inputModalities: ["text", "image"],
  providerOptions: { headers: { "x-purpose": "local" }, body: { order: [1, 2], cache: false } },
} as const

function observed(request: GenerateOptions) {
  const { contextWindow, model, inputModalities, maxTokens, tools, outputFormat,
    reasoningEffort, toolChoice } = request
  return { contextWindow, model, inputModalities, maxTokens, outputFormat, reasoningEffort, toolChoice,
    tools: tools?.map(item => "type" in item ? item : item.name) }
}

async function resolve(settings: object) {
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "Respond.", ...settings })
  const { name, description, model, effort, maxTokens, contextWindow, maxTurns, maxToolCalls, commentary,
    providerOptions, inputModalities, mode, toolChoice, outputFormat, nativeTools } = agent
  const registry = new ModelRegistry()
  const adapter = new Script([answer('{"done":true}')])
  registry.registerAdapter(["p"], adapter)
  const session = agent.createSession({ registry })
  try {
    const response = await session.run("check")
    return { definition: { name, description, model, effort, maxTokens, contextWindow, maxTurns, maxToolCalls,
      commentary,
      providerOptions, inputModalities, mode, toolChoice, outputFormat, nativeTools },
      requests: adapter.requests.map(observed), reason: response.outcome.reason.kind }
  } finally {
    await session.close()
  }
}

async function exercise() {
  const enabled = { ...configured, tools: [tool()] }
  const table = []
  for (const options of [
    {}, { ...configured, outputFormat }, { ...enabled, toolChoice: "auto" },
    { ...enabled, outputFormat: { type: "text" }, toolChoice: "none" }, { ...enabled, toolChoice: "required" },
    { ...enabled, toolChoice: { type: "tool", name: "t" } }, { ...enabled, nativeTools: [search, image],
      toolChoice: { type: "native", name: "web-search" } },
  ]) table.push(await resolve(options))
  return JSON.parse(JSON.stringify(table))
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "options.json"), "utf8"))

it("uses the captured definition for every model request option", async () => {
  expect(await exercise()).toEqual(expected)
})
