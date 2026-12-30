import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type ModelOutputFormat } from "@alvin0/ai-agent-sdk-core"
import { Script, answer, tool } from "./upgrade-fixture"

const schema = { type: "json_schema", name: "answer",
  schema: { type: "object", properties: { done: { type: "boolean" } }, required: ["done"],
    additionalProperties: false } } as const
const text = { type: "text" } as const

interface Example {
  format?: ModelOutputFormat
  invocation?: ModelOutputFormat
  tools?: boolean
  disabled?: boolean
  validation?: "accept" | "reject"
  replies: string[]
}

async function request(row: Example) {
  const registry = new ModelRegistry()
  const adapter = new Script(row.replies.map(value => answer(value)))
  registry.registerAdapter(["p"], adapter)
  const agent = defineAgent({
    id: "a", provider: "p", model: "gpt-6-luna", instructions: "Respond.",
    ...(row.tools ? { tools: [tool()] } : {}),
    ...(row.disabled ? { toolChoice: "none" } : {}),
    ...(row.format ? { outputFormat: row.format } : {}),
  })
  const seen: unknown[] = []
  const session = agent.createSession({ registry })
  try {
    const response = await session.run("check", {
      ...(row.invocation ? { outputFormat: row.invocation } : {}),
      ...(row.validation ? { validateOutput(value: unknown) {
        seen.push(value)
        if (row.validation === "reject") throw Error("validator rejected result")
      } } : {}),
    })
    const { reason } = response.outcome
    return {
      requests: adapter.requests.map(({ outputFormat, toolChoice }) => ({ outputFormat, toolChoice })),
      seen, text: response.text, reason: reason.kind,
      ...(reason.kind === "error" ? { code: reason.failure.code, message: reason.failure.message } : {}),
    }
  } finally {
    await session.close()
  }
}

function invalidName(name: string) {
  try {
    defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "Check.",
      outputFormat: { ...schema, name } })
    return null
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return error.message
  }
}

async function exercise() {
  const valid = '{"done":true}'
  const inputs: Example[] = [
    { format: schema, replies: [valid] },
    { format: text, invocation: schema, replies: [valid], validation: "accept" },
    { format: schema, invocation: text, replies: ["text"], validation: "reject" },
    { format: schema, tools: true, replies: ["plan", valid], validation: "accept" },
    { format: schema, tools: true, disabled: true, replies: [valid] },
    { format: schema, replies: ["not JSON"] },
    { invocation: schema, replies: ["{bad"], validation: "accept" },
    { format: schema, replies: [valid], validation: "reject" },
    { format: schema, replies: ["[1,2]"], validation: "accept" },
    { format: schema, replies: ["null"], validation: "accept" },
  ]
  const cases = []
  for (const row of inputs) cases.push({ ...row, expected: await request(row) })
  return { cases, names: ["", "a b", "a".repeat(65), "a".repeat(64), "item-2_ok"].map(invalidName) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "structured.json"), "utf8"))

it("matches definition, invocation, work stage, final stage and validator behaviour", async () => {
  expect(JSON.parse(JSON.stringify(await exercise()))).toEqual(expected)
})
