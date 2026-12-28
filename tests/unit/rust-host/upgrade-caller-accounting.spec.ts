import { expect, it } from "vitest"
import { direct } from "./upgrade-direct-fixture"
import { batch } from "./upgrade-fixture"

function ledger(log: string[]) {
  return {
    runId: "run", traceId: "1".repeat(32), modelInvocation: {},
    startOperation(kind: string, options?: { data?: { name?: string } }) {
      const id = options?.data?.name ?? kind
      log.push("open " + id)
      return id
    },
    endOperation(id: string, status: string) { log.push("close " + id + " " + status) },
    async recordModelCall() { log.push("record") },
  }
}

it("includes hook operations in a caller's accounting port", async () => {
  const log: string[] = []
  await direct("runTurn", [batch()]).run({
    accounting: ledger(log),
    hooks: {
      beforeStep() { log.push("step") },
      afterToolBatch() { log.push("batch") },
      checkpoint() { log.push("checkpoint") },
      beforeCompletion() { log.push("completion") },
      onTurnEnd() { log.push("end") },
    },
  })
  expect(log).toMatchInlineSnapshot(`
    [
      "open turn",
      "open beforeStep",
      "step",
      "close beforeStep success",
      "open checkpoint",
      "checkpoint",
      "close checkpoint success",
      "record",
      "checkpoint",
      "open checkpoint",
      "close checkpoint success",
      "open afterToolBatch",
      "batch",
      "close afterToolBatch success",
      "open beforeStep",
      "step",
      "close beforeStep success",
      "open checkpoint",
      "checkpoint",
      "close checkpoint success",
      "record",
      "open beforeCompletion",
      "completion",
      "close beforeCompletion success",
      "open onTurnEnd",
      "end",
      "close onTurnEnd success",
      "close turn success",
    ]
  `)
})

it("accounts for a deep agent's internal completion check", async () => {
  const log: string[] = []
  await direct("runAgent").run({ mode: "deep", maxTurns: 1, accounting: ledger(log) })
  expect(log).toMatchInlineSnapshot(`
    [
      "open turn",
      "record",
      "record",
      "open onTurnEnd",
      "close onTurnEnd success",
      "close turn success",
    ]
  `)
})
