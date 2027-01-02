import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { fixture } from "./upgrade-fixture"

interface Reading { kind: string; bytes: number; calls: number; codes: string[] }

it("measures the exact UTF-8 request without counting the host signal", async () => {
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  const rows: Reading[] = JSON.parse(readFileSync(join(dirname(parity), "request_width.json"), "utf8"))
  expect(rows).toHaveLength(4)
  for (const row of rows) {
    const f = await fixture({
      def: row.kind === "tools" ? {} : { tools: [] },
      session: { runtimeLimits: { maxModelRequestBytes: row.bytes } },
    })
    const result = await f.run("hé")
    expect(result.report.modelCalls, JSON.stringify(row)).toHaveLength(row.calls)
    expect(result.report.errors.map(error => error.code)).toEqual(row.codes)
  }
})
