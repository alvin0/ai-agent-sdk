import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { codeMode } from "@alvin0/ai-agent-sdk-code-mode"
import { answer, batch, call, Script } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"

it("requires opt-in and gives an explicit executor priority over the runtime", async () => {
  const events: unknown[] = []
  const program = () => batch(call("go", "run_code", '{"code":"return 1"}'))
  const model = new Script([answer(), program(), answer(), program(), answer()])
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(model) } })
  const provider = (id: string) => codeMode({ executor: { id, async execute() {
    events.push(id)
    return { logs: [], result: 1 }
  } } })
  const definition = { id: "a", instructions: "check", model: { provider: "p", id: "gpt-6-luna" } }
  const runtime = await createAgentRuntime({ providers: [plugin], experimentalCodeMode: provider("default") })
  try {
    await runtime.agent(definition).generate("hi")
    await runtime.agent({ ...definition, experimentalCodeMode: true }).generate("hi")
    const experimentalCodeMode = { provider: provider("explicit") }
    await runtime.agent({ ...definition, experimentalCodeMode }).generate("hi")
    events.push(model.requests.map(request => request.tools?.map(tool => tool.name) ?? []))
  } finally { await runtime.close() }
  const empty = await createAgentRuntime({ providers: [plugin] })
  try {
    empty.agent({ ...definition, experimentalCodeMode: true })
  } catch (error) {
    events.push([(error as { code?: string }).code, (error as Error).message])
  } finally { await empty.close() }
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "program_provider.json"), "utf8"))
  expect(events).toEqual(expected)
})
