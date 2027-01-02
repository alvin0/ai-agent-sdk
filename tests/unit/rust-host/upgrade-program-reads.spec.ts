import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { direct } from "./upgrade-direct-fixture"
import { answer, batch, call, tool } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"

async function exercise(allow: unknown[]) {
  const driver = direct("runTurn", [answer()])
  const reads: string[] = []
  const catalog = driver.tools
  catalog.register(tool(() => 1, "read"))
  catalog.register(tool(() => 1, "script"))
  const tools = {
    get(name: string) { reads.push("get " + name); return catalog.get(name) },
    has(name: string) { reads.push("has " + name); return catalog.has(name) },
    names() { reads.push("names"); return catalog.names() },
    schemas() { reads.push("schemas"); return catalog.schemas() },
    executionMode: catalog.executionMode.bind(catalog),
  }
  const program = { tool: "script", exposure: "code-only", maxCalls: 2, allow }
  await driver.run({ tools, config: { provider: "p", model: "gpt-6-luna" }, experimentalPrograms: [program] })
  return { reads, tools: driver.model.requests.map(r => r.tools?.map(t => t.name)) }
}

it("looks up named children directly and groups sources in catalog order", async () => {
  const events = [await exercise(["read"]), await exercise(["read", { source: "x" }, { source: "y" }])]
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "program_reads.json"), "utf8"))
  expect(events).toEqual(expected)
})

it("loads the requested implementation and protects hidden children at dispatch", async () => {
  const driver = direct("runTurn", [batch(call("a", "script"), call("b", "read")), answer()])
  const calls: string[] = []
  const catalog = driver.tools
  catalog.register(tool(() => calls.push("read"), "read"))
  catalog.register(tool(() => calls.push("script"), "script"))
  const tools = {
    get: catalog.get.bind(catalog), has: catalog.has.bind(catalog),
    names: catalog.names.bind(catalog), schemas: catalog.schemas.bind(catalog),
    executionMode: catalog.executionMode.bind(catalog),
  }
  const program = { tool: "script", exposure: "code-only", maxCalls: 2, allow: ["read"] }
  await driver.run({ tools, config: { provider: "p", model: "gpt-6-luna" }, experimentalPrograms: [program] })
  expect(calls).toEqual(["script"])
  expect(driver.model.requests.map(r => r.tools?.map(t => t.name))).toEqual([["t", "script"], ["t", "script"]])
})
