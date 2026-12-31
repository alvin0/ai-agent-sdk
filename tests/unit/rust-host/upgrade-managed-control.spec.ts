import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentTeam, createDefinedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"
import { gate, openScript } from "./team-script-fixture"

async function steering() {
  const waiting = gate()
  const entered = gate()
  const after = async () => {
    entered.open()
    await waiting.passed()
  }
  const { team, log } = openScript({ lead: [{ after }, { text: "end" }] })
  try {
    const admitted = team.steer("first")
    await entered.passed()
    const next = team.steer("second")
    let seen = false
    const quiet = team.whenQuiet().then(() => { seen = true })
    await Promise.resolve()
    const early = seen
    waiting.open()
    await Promise.all([quiet, team.whenQuiet()])
    return { admitted, next, early, log, status: team.team.members().map(m => m.status) }
  } finally {
    waiting.open()
    await team.dispose()
  }
}

async function outcomes() {
  const { team } = openScript({}, { autoLeadCoordination: false })
  try {
    await team.spawn({ name: "reader", task: "Check." })
    await team.whenQuiet()
    const view = () => {
      const m = team.team.members().find(m => m.name === "reader")
      return { status: m?.status, error: m?.error, outcome: m?.outcome }
    }
    team.team.recordOutcome("reader", {
      kind: "failed", status: "timeout", message: "expired", text: "partial", structured: { step: 2 },
    })
    const failed = view()
    team.team.recordOutcome("reader", { kind: "completed", text: "ok", structured: null })
    return { failed, completed: view() }
  } finally {
    await team.dispose()
  }
}

async function interrupted() {
  const hold = gate()
  const waiting = gate()
  const resumed = gate()
  const { team, inputs } = openScript({
    lead: [
      { call: ["wait_agents", { targets: ["reader"] }], after: async () => { waiting.open() } },
      { after: async () => { resumed.open() } },
    ],
    reader: [{ after: hold.passed }],
  }, { modelToolSurface: "lean" })
  try {
    await team.spawn({ name: "reader", task: "Review." })
    const pending = team.run("start")
    await waiting.passed()
    await new Promise(resolve => setTimeout(resolve, 20))
    const admitted = team.steer("change")
    await resumed.passed()
    const messages = inputs.filter(line => line === "change" || line.includes("interrupted"))
    hold.open()
    await pending
    await team.whenQuiet()
    return { admitted, messages }
  } finally {
    hold.open()
    await team.dispose()
  }
}

async function failed() {
  const { team } = openScript({ lead: [{ fail: "broken" }] })
  try {
    team.steer("go")
    await team.whenQuiet()
    return "ok"
  } catch (e) {
    return (e as Error).message
  } finally {
    await team.dispose()
  }
}

async function attached() {
  const agent = defineAgent({ id: "review", provider: "offline", model: "gpt-6-luna",
    mode: "basic", instructions: "Review.", compaction: false })
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new Script([]))
  const { team } = createDefinedAgentTeam({ registry, team: new AgentTeam({ id: "desk" }), members: [{ agent }] })
  try {
    team.recordOutcome("review", { kind: "failed", message: "late", status: "timeout", text: "partial" })
    const first = team.members()[0]
    team.recordOutcome("review", { kind: "completed", text: "recovered", structured: null })
    return [first, team.members()[0]].map(item => ({ status: item?.status, outcome: item?.outcome }))
  } finally {
    await team.dispose()
  }
}

async function sample() {
  return { steering: await steering(), outcomes: await outcomes(), attached: await attached(),
    interrupted: await interrupted(), failed: await failed() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("joins steered lead work and accepts an externally recorded settlement", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "managed_control.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
