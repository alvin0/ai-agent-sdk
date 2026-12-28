import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, Script } from "./upgrade-fixture"

const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })

it("protects the resolved task and write scope passed to both worker factories", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const log: unknown[] = []
  const team = createManagedAgentTeam({
    lead: agent("lead"), registry, progressUpdates: false,
    workerFactory(request) {
      log.push(Reflect.set(request, "task", "changed"), Reflect.set(request.writes, 0, "other"))
      return agent("worker")
    },
    workerSessionOptionsFactory(request) {
      log.push(request.task, request.writes, Object.isFrozen(request), Object.isFrozen(request.dependsOn))
      return {}
    },
  })
  try {
    await team.spawn({ name: "helper", task: "work", writes: ["a.md"] })
    await team.whenQuiet()
    expect(log).toMatchInlineSnapshot(`
      [
        false,
        false,
        "work",
        [
          "a.md",
        ],
        true,
        true,
      ]
    `)
  } finally { await team.dispose() }
})

it("keeps the estimator's report immutable without freezing the invocation", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([answer().filter(e => e.type !== "usage")]))
  const log: boolean[] = []
  const session = agent("lead").createSession({ registry, usagePolicy: { onMissing: "estimate",
    estimator: { id: "local", estimate(input) {
      log.push(Reflect.set(input, "extra", 1), Reflect.set(input.report, "provider", "other"),
        Reflect.set(input.request, "extra", 1), Object.isFrozen(input.request.messages))
      return { inputTokens: 1, outputTokens: 1 }
    } },
  } })
  try {
    await session.run("hi")
    expect(log).toMatchInlineSnapshot(`
      [
        true,
        false,
        true,
        true,
      ]
    `)
  } finally { await session.close() }
})
