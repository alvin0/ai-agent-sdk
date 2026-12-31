import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import {
  createMemorySpillStore, defineTool, renderToolError, TOOL_ERROR_CODES, ToolError, toolErrorDisposition, toolFailure,
  type ToolErrorRendering,
} from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, Script, tool } from "./upgrade-fixture"

const failure = toolFailure("safe failure", "REMOTE_FAILURE", {
  meta: { note: 1 }, additionalContext: [{ type: "text", text: "Read this." }],
})
const options: (ToolErrorRendering | undefined)[] = [
  undefined, false, error => error.message + " (" + error.code + ")", () => "  ", () => { throw Error("fallback") },
]

function helper() {
  const custom = { ...failure, content: [{ type: "text" as const, text: "policy" }] }
  return {
    codes: TOOL_ERROR_CODES, failure, rendered: options.map(option => renderToolError(failure, option)),
    retained: renderToolError(custom, () => "replace") === custom && renderToolError(failure, false) === failure,
    choices: [ToolError.fatal("fatal"), ToolError.respondToModel("recover"), new Error("other")]
      .map(error => ({
        disposition: toolErrorDisposition(error),
        code: error instanceof ToolError ? error.code : null,
      })),
  }
}

async function run(toolErrorRendering?: ToolErrorRendering, limit?: number) {
  const registry = new ModelRegistry()
  const model = new Script([batch(), answer("done")])
  registry.registerAdapter(["p"], model)
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "call t",
    tools: [tool(() => { throw ToolError.respondToModel("safe failure", "REMOTE_FAILURE") })] })
  const session = agent.createSession({ registry, compaction: false,
    ...(toolErrorRendering === undefined ? {} : { toolErrorRendering }),
    ...(limit === undefined ? {} : { runtimeLimits: { maxToolResultTokens: limit, toolResultOverflow: "truncate" } }),
  })
  try {
    const response = await session.run("check")
    const block = model.requests[1]?.messages.flatMap(row => row.content).find(value => value.type === "tool-result")
    return { text: response.text, error: block?.isError, content: block?.content }
  } finally {
    await session.close()
  }
}

async function spill(toolResultOverflow: "truncate" | "spill" | "auto") {
  const memory = createMemorySpillStore()
  let saved = false
  const spillStore = { ...memory, save(...args: Parameters<typeof memory.save>) {
    saved = true
    return memory.save(...args)
  } }
  const registry = new ModelRegistry()
  const model = new Script([batch(), answer()])
  registry.registerAdapter(["p"], model)
  const dump = defineTool({ name: "t", description: "t", parameters: { type: "object" },
    execute: () => "help ".repeat(100), maxOutputTokens: 50 })
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "call t", tools: [dump] })
  const session = agent.createSession({ registry, spillStore, compaction: false,
    runtimeLimits: { maxToolResultTokens: 24, toolResultOverflow } })
  try {
    await session.run("check")
    const block = model.requests[1]?.messages.flatMap(row => row.content).find(value => value.type === "tool-result")
    return { content: block?.content, saved }
  } finally {
    await session.close()
  }
}

async function fatal() {
  const failure = ToolError.fatal("broken", "BROKEN_CONTRACT")
  const registry = new ModelRegistry()
  const model = new Script([batch(), answer()])
  registry.registerAdapter(["p"], model)
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "call t",
    tools: [tool(() => { throw failure })] })
  const session = agent.createSession({ registry, compaction: false })
  try {
    await session.run("check")
    return null
  } catch (error) {
    return { calls: model.requests.length, original: error === failure || (error as Error).cause === failure }
  } finally {
    await session.close()
  }
}

async function sample() {
  const seen: string[] = []
  const rows = []
  for (const option of options) rows.push(await run(option))
  rows.push(await run(error => {
    seen.push(error.code, error.message)
    return "read me ".repeat(600)
  }, 90))
  return { ...helper(), rows, seen, fatal: await fatal(), spills: [await spill("truncate"), await spill("spill"),
    await spill("auto")] }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("renders only the default failure content before limiting the model-facing tool result", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "tool_values.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
