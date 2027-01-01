import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { openScript } from "./team-script-fixture"

async function outcome(tasks: object[], options: object, join?: boolean) {
  const { team, inputs } = openScript({ lead: [["spawn_agents", { tasks, join }]] }, options)
  try {
    const { text } = await team.run("hi")
    await team.whenQuiet()
    const reply = inputs.find(input => input.startsWith("= "))?.slice(2)
    const notices = inputs.filter(input => input.startsWith("Managed batch settlement"))
    return { text, workers: team.workers().map(worker => worker.name), reply, notices }
  } finally { await team.dispose() }
}

async function sample() {
  const cases = []
  const small = ["a", "b", "c"].map(name => ({ name, task: "TASK-" + name + " do" }))
  for (const team of [{ maxMessageBytes: 12 }, { maxMailboxBytes: 30 }]) {
    cases.push(await outcome(small, { team, progressiveToolDisclosure: true }))
  }
  const large = Array.from({ length: 100 }, (_, i) => ({
    name: "n" + String(i).padStart(59, "x"), task: "t", item_id: "i" + String(i).padStart(127, "y"),
  }))
  for (const join of [undefined, true]) {
    cases.push(await outcome(large, { maxWorkers: 100, maxQueued: 100 }, join))
  }
  for (const join of [undefined, true]) {
    const withIds = small.map(task => ({ ...task, item_id: "piece-" + task.name }))
    cases.push(await outcome(withIds, { team: { maxMessageBytes: 12 }, progressiveToolDisclosure: true }, join))
  }
  cases.push(await outcome([{ name: "w", task: "read", item_ids: ["unused"] }], {}))
  const one = { name: "w", task: "read", item_id: "same" }
  cases.push(await outcome([], {}))
  cases.push(await outcome([one, { ...one, name: "other" }], {}))
  cases.push(await outcome([one, { ...one, item_id: "other" }], {}))
  return cases
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("reports a batch with no deliverable task and refuses oversized coverage before dispatch", async () => {
  const reference = readFileSync(join(dirname(parity), "team_batch_admission.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(reference))
})
