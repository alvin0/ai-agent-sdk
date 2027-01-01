import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineTool, type JsonValue } from "@alvin0/ai-agent-sdk-core/tools"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { answer, batch, call, fixture } from "./upgrade-fixture"

function nested(depth: number) {
  let value: unknown = 1
  for (let i = 1; i < depth; i++) value = [value]
  return { value }
}

async function sample() {
  const results: unknown[] = []
  const calls: unknown[] = []
  let reads = 0
  const child = defineTool({
    name: "read", description: "read", parameters: { type: "object" },
    experimentalOutputSchema: { type: "object", patternProperties: { a: {} } },
    execute(input) {
      const text = JSON.stringify(input)
      calls.push(text.length < 80 ? text : text.length)
      return 1
    },
  })
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(request, bridge) {
    results.push(request.catalog.map(t => [t.name, t.output, t.outputSchema]))
    const hidden = Object.defineProperty({}, "only", { value: "secret" })
    const getter = Object.defineProperty({}, "never", { get() { reads++; return "unexpected" } })
    for (const args of [
      { match: "a1".match(/\d/) }, hidden, getter, nested(64), nested(65), nested(80),
      { values: Array(16384).fill(0) }, { values: Array(16385).fill(0) }, { tail: true },
    ]) {
      const row = await bridge.call("read", args as JsonValue)
      results.push(row.ok ? row.value : row.code)
    }
    return { logs: [], result: 1 }
  } } })
  const f = await fixture({ def: { tools: [child, code] },
    session: { experimentalPrograms: [{ tool: code.name, allow: ["read"], maxCalls: 12 }] },
    replies: [batch(call("a", code.name, '{"code":"go"}')), answer("ok")] })
  await f.run()
  return { results, calls, reads }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("snapshots child arguments before dispatch and retains unsupported declarations", async () => {
  const expected = readFileSync(join(dirname(parity), "program_arguments.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
