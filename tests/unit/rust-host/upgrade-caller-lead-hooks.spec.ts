import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, Script } from "./upgrade-fixture"

it("calls the current lead hook methods on the application receiver", async () => {
  const calls: string[] = []
  class Hooks {
    #name = "lead"
    beforeStep() { calls.push("previous step"); return { kind: "proceed" as const } }
    onTurnEnd() { calls.push("previous end"); return undefined }
    step() { calls.push(this.#name + " step"); return { kind: "proceed" as const } }
    end() { calls.push(this.#name + " end"); return undefined }
  }
  const hooks = new Hooks()
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([answer()]))
  const agent = (id: string) => defineAgent({ id, provider: "p", model: "gpt-6-luna", instructions: "x" })
  const managed = createManagedAgentTeam({ registry, lead: agent("lead"), workerTemplate: agent("worker"),
    leadSessionOptions: { hooks }, progressUpdates: false })
  hooks.beforeStep = hooks.step
  hooks.onTurnEnd = hooks.end
  try {
    await managed.run("go")
    expect(calls).toMatchInlineSnapshot(`
      [
        "lead step",
        "lead end",
      ]
    `)
  } finally { await managed.dispose() }
})

it("reads a named coordination callback added before the first lead run", async () => {
  const calls: string[] = []
  const hooks: { beforeStep?: () => { kind: "proceed" } } = {}
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([answer()]))
  const agent = (id: string) => defineAgent({ id, provider: "p", model: "gpt-6-luna", instructions: "x" })
  const managed = createManagedAgentTeam({ registry, lead: agent("lead"), workerTemplate: agent("worker"),
    leadSessionOptions: { hooks }, progressUpdates: false })
  hooks.beforeStep = () => { calls.push("new"); return { kind: "proceed" } }
  try {
    await managed.run("go")
    expect(calls).toMatchInlineSnapshot(`
      [
        "new",
      ]
    `)
  } finally { await managed.dispose() }
})
