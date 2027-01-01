import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createDefinedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, Script } from "./upgrade-fixture"

const path = join(dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"), "team_activation.json")
const names = ["lead", "peer"] as const

async function heldWake(stop: boolean) {
  const model = new Script([])
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], model)
  const { team } = createDefinedAgentTeam({ team: { id: "desk" }, registry, members: names.map(name => ({
    name, agent: defineAgent({ id: name, provider: "offline", model: "gpt-6-luna", instructions: "Answer." }),
  })) })
  let release!: () => void
  try {
    team.markPending("peer", new Promise<void>(done => { release = done }))
    await team.followup("lead", "peer", "question")
    const before = model.requests.length
    if (stop) await team.cancel("peer")
    team.markPending("peer", undefined)
    release()
    await team.whenIdle("peer")
    return [before, model.requests.length]
  } finally {
    release()
    await team.dispose()
  }
}

it("holds a wake until start is released and permits cancellation while held", async () => {
  const expected = JSON.parse(readFileSync(path, "utf8"))
  expect(await heldWake(false)).toEqual(expected.ready)
  expect(await heldWake(true)).toEqual(expected.cancel)
})
async function interrupt() {
  const model = new Script([batch(call("a", "wait_agents", JSON.stringify({ targets: ["peer"] }))), answer()])
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], model)
  const group = createDefinedAgentTeam({ team: { id: "desk" }, registry, members: names.map(name => ({
    name, agent: defineAgent({ id: name, provider: "offline", model: "gpt-6-luna", instructions: "Answer." }),
  })) })
  const team = group.team
  let release!: () => void
  team.markPending("peer", new Promise<void>(done => { release = done }))
  try {
    const run = group.run("lead", "ask")
    await expect.poll(() => {
      try { team.beginWait("peer", ["lead"])() } catch (error) {
        if (error instanceof Error && "code" in error) return error.code
        throw error
      }
      return undefined
    }).toBe("TEAM_WAIT_CYCLE")
    team.notifySteer("lead")
    await run
    const messages = model.requests.at(-1)?.messages ?? []
    for (const { content } of messages) {
      if (typeof content === "string") continue
      for (const block of content) {
        if (block.type !== "tool-result") continue
        const part = block.content.find(item => item.type === "text")
        if (part?.type !== "text") continue
        const { interrupted, settled, timedOut } = JSON.parse(part.text)
        return { interrupted, settled, timedOut }
      }
    }
    throw new Error("missing wait result")
  } finally {
    team.markPending("peer", undefined)
    release()
    await team.dispose()
  }
}

it("steers a model out of a parked wait without waking its target", async () => {
  const expected = JSON.parse(readFileSync(path, "utf8"))
  expect(await interrupt()).toEqual(expected.steer)
})
