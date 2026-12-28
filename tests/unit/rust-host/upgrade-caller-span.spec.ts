import { expect, it } from "vitest"
import { createCoreSpan, defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createObservability, MemoryObservationExporter } from "@alvin0/ai-agent-sdk-core/observability"
import { Script } from "./upgrade-fixture"

it("passes an editable input and a frozen parent to the session span factory", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const exporter = new MemoryObservationExporter()
  const seen = new Set<string>()
  const observation = createObservability({
    exporters: [{ exporter, requirement: "best-effort", boundary: "none" }],
    openSpan(input) {
      if (input.name === "sdk.agent.run" || input.name === "sdk.agent.turn") {
        seen.add([input.name, Reflect.set(input, "extra", 1), input.parent && Object.isFrozen(input.parent)].join("/"))
      }
      return createCoreSpan(input)
    },
  })
  const agent = defineAgent({ id: "agent", provider: "p", model: "gpt-6-luna", instructions: "x" })
  const session = agent.createSession({
    registry, observation, observationResource: { sdkName: "ai-agent-sdk", sdkVersion: "caller", runtime: "unknown" },
  })
  try {
    await session.run("test")
    await observation.flush()
    const resource = exporter.events().find(e => e.name === "sdk.agent.run")?.resource.sdkVersion
    expect({ seen, resource }).toMatchInlineSnapshot(`
      {
        "resource": "caller",
        "seen": Set {
          "sdk.agent.run/true/",
          "sdk.agent.turn/true/true",
        },
      }
    `)
  } finally {
    await session.close()
    await observation.shutdown()
  }
})
