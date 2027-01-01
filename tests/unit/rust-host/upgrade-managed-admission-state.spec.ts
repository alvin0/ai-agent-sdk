import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { gate, openScript } from "./team-script-fixture"
import { tool } from "./upgrade-fixture"

async function closeBlocked(nextName: string) {
  const entered = gate(), finish = gate()
  const slow = { ...tool(), async execute() {
    entered.open()
    await finish.passed()
    return 1
  } }
  const { team } = openScript({ alpha: [["t", {}]] }, {
    maxWorkers: 1, closeTimeoutMs: 20, workerSessionOptions: { tools: [slow] },
  })
  try {
    await team.spawn({ name: "alpha", task: "job", context: "fresh" })
    await entered.passed()
    await team.closeWorker("alpha")
    const workers = team.workers().map(w => [w.name, w.status])
    const pending = team.team.members().find(m => m.name === "alpha")
    const observation = pending && { status: pending.status, error: pending.error, outcome: pending.outcome }
    const next = await team.spawn({ name: nextName, task: "again", context: "fresh" })
      .then(() => "started", error => String(error))
    finish.open()
    await new Promise(resolve => setImmediate(resolve))
    await team.whenQuiet()
    const settled = team.workers().map(w => [w.name, w.status])
    const after = await team.spawn({ name: "alpha", task: "after", context: "fresh" })
      .then(() => "started", error => String(error))
    await team.whenQuiet()
    return { workers, observation, next, settled, after }
  } finally {
    finish.open()
    await team.dispose()
  }
}

async function writes() {
  const entered = gate(), finish = gate()
  const slow = { ...tool(), async execute() {
    entered.open()
    await finish.passed()
    return 1
  } }
  const { team } = openScript({ alpha: [["t", {}]] }, {
    maxWorkers: 3, closeTimeoutMs: 20, workerSessionOptions: { tools: [slow] },
  })
  const workers = () => team.workers().map(w => [w.name, w.status])
  try {
    await team.spawn({ name: "alpha", task: "job", context: "fresh", writes: ["src"] })
    await entered.passed()
    await team.spawn({ name: "reader", task: "read", dependsOn: ["alpha"] })
    await team.spawn({ name: "writer", task: "write", dependsOn: ["alpha"], writes: ["src/lib.rs"] })
    await team.closeWorker("alpha")
    await new Promise(resolve => setImmediate(resolve))
    const during = workers()
    finish.open()
    await team.whenQuiet()
    return { during, after: workers() }
  } finally {
    finish.open()
    await team.dispose()
  }
}

async function queued() {
  const entered = gate(), release = gate()
  const tasks = ["alpha", "beta"].map(name => ({ name, task: "do " + name }))
  const { team } = openScript({
    lead: [["spawn_agents", { tasks }]],
    alpha: [{ after: async () => { entered.open(); await release.passed() } }],
  }, { maxWorkers: 1, maxQueued: 2 })
  try {
    const run = team.run("hi")
    await entered.passed()
    await new Promise(resolve => setImmediate(resolve))
    const snapshot = team.snapshot().members.map(m => m.name)
    const workers = team.workers().map(w => w.name)
    release.open()
    await run
    await team.whenQuiet()
    return { snapshot, workers, after: team.snapshot().members.map(m => m.name) }
  } finally {
    release.open()
    await team.dispose()
  }
}

async function sample() {
  return {
    slot: await closeBlocked("beta"), name: await closeBlocked("alpha"), queued: await queued(), writes: await writes(),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
// A timed-out close frees the slot for beta. The name alpha and writes under src
// stay reserved until the tool that ignored its signal returns.
it("frees a timed-out worker's slot before its name and write scopes, and hides queued members", async () => {
  const expected = readFileSync(join(dirname(parity), "managed_admission_state.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
