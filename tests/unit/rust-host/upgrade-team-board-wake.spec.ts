import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { gate, openScript } from "./team-script-fixture"

async function failedWorker() {
  const { team, log } = openScript({ alpha: [{ fail: "broken" }], beta: [{ text: "done" }] }, { collaboration: true })
  try {
    for (const name of ["alpha", "beta"]) {
      await team.spawn({ name, task: "check", context: "fresh" })
      await team.awaitWorker(name)
    }
    const before = log.length
    for (const id of ["one", "two"]) {
      await team.collaboration!.board.create("lead", { id, title: id })
      await team.whenQuiet()
    }
    return { workers: team.workers().map(w => [w.name, w.status]), after: log.slice(before) }
  } finally { await team.dispose() }
}

async function occupied(scope: boolean) {
  const writes = scope ? ["src"] : []
  const start = gate()
  const finish = gate()
  const after = () => { start.open(); return finish.passed() }
  const { team, log } = openScript({ beta: [{ after }] }, { collaboration: true, maxWorkers: scope ? 2 : 1 })
  try {
    await team.spawn({ name: "alpha", task: "first", writes, context: "fresh" })
    await team.awaitWorker("alpha")
    await team.spawn({ name: "beta", task: "second", writes, context: "fresh" })
    await start.passed()
    const before = log.length
    await team.collaboration!.board.create("lead", { id: "task", title: "task" })
    finish.open()
    await team.whenQuiet()
    const atRest = log.slice(before)
    const startManual = log.length
    await team.team.sendMessage({ from: "lead", target: "alpha", message: "resume", delivery: "wakeup" })
    await team.whenQuiet()
    return { atRest, manual: log.slice(startManual) }
  } finally {
    finish.open()
    await team.dispose()
  }
}

async function sample() {
  return { failed: await failedWorker(), occupied: await occupied(false), scope: await occupied(true) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("offers ready work to idle workers and respects the current capacity", async () => {
  const expected = readFileSync(join(dirname(parity), "team_board_wake.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
