// The independent Rust consumer checks the same stable observations against this file.
import { readFileSync } from "node:fs"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { Script, answer, batch, call, sleep } from "./upgrade-fixture"

const fixturePath = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: Record<string, unknown> = JSON.parse(readFileSync(fixturePath, "utf8"))
const definition = { id: "helper", provider: "mock", model: "m-1", instructions: "Be short." }
const question = "Weather in Hue?"

function requestView(request: GenerateOptions) {
  return {
    provider: request.provider, model: request.model, system: request.system,
    messages: request.messages.map(message => [message.role, message.content]),
    tools: request.tools ?? [], choice: request.toolChoice ?? null,
  }
}

function registryFor(model: Script) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["mock"], model)
  return registry
}

it("checks the agent definition and opens a session", async () => {
  expect(() => defineAgent({ ...definition, id: "" })).toThrow()
  expect(() => defineAgent({ ...definition, maxTurns: 0 })).toThrow()
  const session = defineAgent(definition).createSession({ registry: registryFor(new Script([])) })
  await session.close()
})

it.each([
  ["answer", undefined], ["weather", { city: "Hue" }], ["invalid", {}], ["failure", { city: "fail" }],
] as const)("shares request, stream, result and usage for %s", async (name, args) => {
  let executions = 0
  const weather = defineTool({
    name: "weather", description: "Weather of a city",
    parameters: { type: "object", properties: { city: { type: "string" } }, required: ["city"] },
    parse(raw: unknown) {
      if (!raw || typeof raw !== "object" || !("city" in raw) || typeof raw.city !== "string") {
        throw Error("missing field `city`")
      }
      return { city: raw.city }
    },
    execute({ city }) {
      executions++
      if (city === "fail") throw Error("offline")
      return { city, degrees: 21 }
    },
  })
  const first = args ? [batch(call("w1", "weather", JSON.stringify(args)))] : []
  const model = new Script([...first, answer("21 C")])
  const agent = defineAgent({ ...definition, tools: args ? [weather] : [] })
  const session = agent.createSession({ registry: registryFor(model) })
  try {
    const events = []
    const reader = session.stream(question)
    for await (const event of reader) {
      events.push(event.type)
      if (event.type === "text-delta") await sleep(15)
    }
    const { text, outcome, report } = await reader.result
    expect({
      events, requests: model.requests.map(requestView), executions, text, reason: outcome.reason.kind,
      steps: outcome.steps, toolCalls: outcome.toolCalls, usage: outcome.usage, modelCalls: report.modelCalls.length,
    }).toEqual(expected[name])
  } finally {
    await session.close()
  }
})
