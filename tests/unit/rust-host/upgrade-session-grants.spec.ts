import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { Script, answer } from "./upgrade-fixture.ts"

it("reads the live registry on every create even when the agent and the option keys stay the same", async () => {
  const agent = defineAgent({ id: "probe", provider: "mock", model: "gpt-6-luna", instructions: "Read." })
  const seen: ModelRegistry[] = []
  const options = { get registry() {
    const registry = new ModelRegistry()
    registry.registerAdapter(["mock"], new Script([answer(String(seen.length))]))
    seen.push(registry)
    return registry
  } }
  const first = agent.createSession(options)
  const second = agent.createSession(options)
  try {
    expect(seen).toHaveLength(2)
    expect(first.memory).not.toBe(second.memory)
    expect(first.history).not.toBe(second.history)
    expect((await second.run("second")).text).toBe("1")
    expect((await first.run("first")).text).toBe("0")
    const cause = new Error("registry getter")
    expect(() => agent.createSession({ get registry(): never { throw cause } })).toThrow(cause)
    expect(() => agent.createSession({ ...options, runtimeLimits: { maxTotalTokens: 0 } }))
      .toThrow("agent runtimeLimits.maxTotalTokens must be a positive safe integer")
  } finally {
    await first.close()
    await second.close()
  }
})
