import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import type { WriteScopeConflictPolicy } from "@alvin0/ai-agent-sdk-core/agent"
import { gate, openScript } from "./team-script-fixture"

async function overlap(writeScopePolicy: WriteScopeConflictPolicy) {
  const started = gate(), finish = gate()
  const after = () => { started.open(); return finish.passed() }
  const { team } = openScript({ alpha: [{ after }] }, { writeScopePolicy, maxWorkers: 2 })
  const writes = ["src/index.ts"]
  try {
    await team.spawn({ name: "alpha", task: "first", writes, context: "fresh" })
    await started.passed()
    const worker = await team.spawn({ name: "beta", task: "second", writes, context: "fresh" })
    return worker.warnings ?? []
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { code: Reflect.get(error, "code") ?? null, message: error.message }
  } finally {
    finish.open()
    await team.dispose()
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("reports each write conflict policy while a worker still owns a file", async () => {
  const actual = { reject: await overlap("reject"), warn: await overlap("warn"), off: await overlap("off") }
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "write_scope.json"), "utf8"))
  expect(actual).toEqual(expected)
})
