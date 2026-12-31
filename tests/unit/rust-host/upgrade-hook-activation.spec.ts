import { ModelRegistry, defineAgent } from "@alvin0/ai-agent-sdk-core"
import { defineSkill } from "@alvin0/ai-agent-sdk-core/agent"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { expect, it } from "vitest"
import { Script, answer, batch, call, rejected } from "./upgrade-fixture"

const skill = defineSkill({ id: "proofread", name: "Proofread", description: "Spelling.", instructions: "Check." })
const load = (id: string) => batch(call(id, "load_skill", JSON.stringify({ skillId: skill.id })))
const activated = "runtime proofread - -"

interface Loaded { source: string, loadReason: string, id?: string, turn?: number, step?: number }

function recording(stop = false) {
  const log: string[] = []
  const hooks = { afterToolBatch() { log.push("user") } }
  const lifecycleHooks = {
    InstructionsLoaded: [{ handler(input: Loaded) {
      if (input.loadReason !== "skill-activated") return
      log.push([input.source, input.id, input.turn ?? "-", input.step ?? "-"].join(" "))
      if (stop) return { continue: false, stopReason: "stop here" }
      return undefined
    } }],
    PostToolBatch: [{ handler() { log.push("batch") } }],
  }
  return { log, hooks, lifecycleHooks }
}

function environment() {
  const registry = new ModelRegistry()
  const model = new Script([load("one"), answer(), load("two"), answer(), answer()], true)
  registry.registerAdapter(["p"], model)
  const agent = defineAgent({ id: "a", instructions: "x", provider: "p", model: "test", skills: [skill] })
  return { registry, agent, model }
}

it("publishes activation once between user and lifecycle batch handlers", async () => {
  const { log, hooks, lifecycleHooks } = recording()
  const { registry, agent } = environment()
  const session = agent.createSession({ registry, lifecycleHooks, hooks })
  try {
    await session.run("one")
    await session.run("two")
    expect(log).toEqual(["user", "runtime proofread 1 1", "batch", "user", "batch"])
  } finally { await session.close() }
})

it("reports externally activated skills before the next request without a user batch hook", async () => {
  const { log, lifecycleHooks } = recording()
  const { registry, agent, model } = environment()
  const session = agent.createSession({ registry, lifecycleHooks })
  try {
    await session.skills?.discover()
    await session.skills?.activate(skill.id)
    model.beforeChunk = () => { if (!log.includes("model")) log.push("model") }
    await session.run("one")
    expect(log).toEqual([activated, "model", "batch"])
  } finally { await session.close() }
})

it("publishes restored skills before model work and only once per resumed session", async () => {
  const { log, lifecycleHooks } = recording()
  const { registry, agent, model } = environment()
  const writer = agent.createSession({ registry })
  try {
    await writer.run("one")
    const reader = agent.resumeSession({ registry, snapshot: writer.snapshot(), lifecycleHooks })
    try {
      model.beforeChunk = () => { if (!log.includes("model")) log.push("model") }
      await reader.run("two")
      await reader.run("three")
      expect(log).toEqual([activated, "model", "batch"])
    } finally { await reader.close() }
  } finally { await writer.close() }
})

it("stops the turn before PostToolBatch when the skill hook stops", async () => {
  const { log, hooks, lifecycleHooks } = recording(true)
  const { registry, agent, model } = environment()
  const session = agent.createSession({ registry, hooks, lifecycleHooks })
  try {
    const error = await rejected(session.run("one"))
    expect(error.code).toBe("LIFECYCLE_HOOK_STOP")
    expect(log).toEqual(["user", "runtime proofread 1 1"])
    expect(model.requests).toHaveLength(1)
  } finally { await session.close() }
})

it("keeps skill claims separate across sessions of a single agent", async () => {
  const { registry, agent } = environment()
  const first = recording()
  const second = recording()
  const a = agent.createSession({ registry, lifecycleHooks: first.lifecycleHooks })
  const b = agent.createSession({ registry, lifecycleHooks: second.lifecycleHooks })
  try {
    await a.run("one")
    await b.run("two")
    expect(first.log).toEqual(["runtime proofread 1 1", "batch"])
    expect(second.log).toEqual(first.log)
  } finally {
    await a.close()
    await b.close()
  }
})

it.each([false, true])("delivers skill messages at admission and after the batch (program %s)", async program => {
  const log: string[] = []
  const messages: unknown[] = []
  const registry = new ModelRegistry()
  const code = createCodeModeTool({ executor: { id: "fixture", async execute() {
    return { logs: [], result: "done" }
  } } })
  const second = defineSkill({ id: "verify", name: "Verify", description: "Facts.", instructions: "Read." })
  const first = program ? batch(call("outer", code.name, JSON.stringify({ code: "go" }))) : load("one")
  registry.registerAdapter(["p"], new Script([first, answer()], true))
  const agent = defineAgent({ id: "a", instructions: "x", provider: "p", model: "test",
    tools: program ? [code] : [], skillIds: [skill.id, second.id] })
  const session = agent.createSession({
    registry, skills: [skill, second],
    ...(program ? { experimentalPrograms: [{ tool: code.name, allow: ["load_skill"], maxCalls: 1 }] } : {}),
    hooks: { async afterToolBatch() {
      log.push("user")
      await session.skills?.activate(second.id)
    } },
    lifecycleHooks: {
      UserPromptSubmit: [{ handler() { log.push("prompt") } }],
      InstructionsLoaded: [{ matcher: "skill-activated", handler(e: Loaded) {
        log.push(e.id ?? "-")
        return { systemMessage: e.id ?? "-" }
      } }],
      PostToolBatch: [{ handler() { log.push("batch") } }],
    },
  })
  try {
    await session.skills?.discover()
    await session.skills?.activate(skill.id)
    await session.run("one", { onEvent(event) {
      if (event.type === "hook-system-message") messages.push([event.message, event.turn ?? "-", event.step ?? "-"])
    } })
    expect({ log, messages }).toEqual({
      log: ["proofread", "prompt", "user", "verify", "batch"],
      messages: [["proofread", "-", "-"], ["verify", 1, 1]],
    })
  } finally { await session.close() }
})
