import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime, type GenerateOptions, type ModelCallReport,
  type ModelInvocationContext } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { answer, Script } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const format = { type: "json_schema", name: "answer", schema: {
  type: "object", properties: { done: { type: "boolean" } }, required: ["done"], additionalProperties: false,
} } as const
const providerOptions = { headers: { "x-app": "desk" }, body: { mode: "active", unset: null } }
const text = '{"done":true}'

function observe(model: Script) {
  const log: unknown[] = []
  const stream = model.stream.bind(model)
  model.stream = (options: GenerateOptions, context?: ModelInvocationContext) => {
    log.push([options.outputFormat, context?.providerOptions])
    return stream(options)
  }
  return log
}

async function runDirect(entry: typeof entries[number]) {
  const { model, run } = direct(entry, [answer(text)])
  const requests = observe(model)
  const parsed: unknown[] = []
  const accounting = {
    runId: "run", traceId: "1".repeat(32), modelInvocation: { providerOptions },
    startOperation: () => "operation", endOperation() {},
    async recordModelCall(report: ModelCallReport) { return { report } },
    recordError() {}, async finalize() {},
  }
  const result = await run({ config: { provider: "p", model: "gpt-6-luna" }, accounting, tools: undefined,
    outputFormat: format, validateOutput(value: unknown) { parsed.push(value) } })
  if (!result || !("text" in result)) throw Error("missing turn text")
  return { requests, parsed, text: result.text }
}

async function bound(invalid = false) {
  const model = new Script([answer(text)])
  const requests = observe(model)
  const parsed: unknown[] = []
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], defaultModel: { provider: "p", id: "gpt-6-luna" },
    setup(registry) { registry.registerAdapter(model) } })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  try {
    const agent = runtime.agent({ id: "desk", instructions: "Use the schema.", providerOptions })
    const result = await agent.generate("hi", { structuredOutput: {
      name: format.name, schema: { jsonSchema: format.schema, parse(value) {
        parsed.push(value)
        return { result: invalid ? Number.NaN : 42 }
      } },
    } })
    return { requests, parsed, text: result.text, output: result.output }
  } catch (error) {
    if (invalid && error instanceof Error && "code" in error) return { code: error.code, message: error.message }
    throw error
  } finally { await runtime.close() }
}

it("passes provider options to the adapter and retains the synchronous parser result", async () => {
  const result = { direct: await Promise.all(entries.map(runDirect)), bound: await bound(), invalid: await bound(true) }
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "request_context.json"), "utf8"))
  expect(result).toEqual(expected)
})
