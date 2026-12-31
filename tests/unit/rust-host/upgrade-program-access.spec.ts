import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineToolSource } from "@alvin0/ai-agent-sdk-core/tools"
import { codeMode, type CodeModeExecutor, normalizeCode, renderCodeModeTypes } from "@alvin0/ai-agent-sdk-code-mode"
import { batch, call, fixture, tool } from "./upgrade-fixture"

function executor(events: unknown[]): CodeModeExecutor {
  let handle = ""
  return { id: "recorder", async execute(request, bridge) {
    events.push({ catalog: request.catalog.map(t => t.name), wall: request.limits.wallMs })
    if (request.code === "types") {
      events.push([renderCodeModeTypes(request.catalog), renderCodeModeTypes(request.catalog, { maxBytes: 8 }),
        normalizeCode("  return 4  ").split("\n", 1)[0]])
    } else if (request.code === "save") {
      const first = await bridge.call("read", {}, { retain: true })
      if (first.ok) handle = first.handle ?? ""
      const second = await bridge.call("write", {})
      events.push([first.ok, second.ok ? "ok" : second.code])
    } else {
      const result = bridge.load(handle)
      events.push(result.ok ? [result.value, result.schema, result.provenance.parentCallId] : result.code)
    }
    return { logs: [], result: "ran" }
  } }
}

const cases: [string, object, object | false | undefined][] = [
  ["default", {}, undefined],
  ["hidden", {}, undefined],
  ["types", {}, undefined],
  ["group", { allow: [{ source: "group" }] }, { allow: ["read", "write"] }],
  ["both", { exposure: "both" }, undefined],
  ["disabled", {}, false],
  ["named", { toolName: "js", allow: ["read"] }, undefined],
  ["inherit", {}, { allow: ["read"] }],
  ["narrow", { exposure: "both" }, { allow: ["read"], exposure: "code-only", maxCalls: 1, limits: { wallMs: 500 } }],
  ["outside", { allow: ["write"] }, { allow: ["read"] }],
  ["widen", {}, { exposure: "both" }],
  ["extra", { maxCalls: 1 }, { maxCalls: 2 }],
  ["time", {}, { limits: { wallMs: 2000 } }],
  ["collide", { toolName: "read" }, undefined],
  ["forced", {}, undefined],
]

function toolsFor(mode: string) {
  const read = tool(() => 7, "read"), write = tool(() => 8, "write")
  if (mode !== "group") return { tools: [read, write] }
  return { tools: [write], toolSources: [defineToolSource({
    id: "group", snapshot: () => ({ revision: "1", tools: [read] }),
  })] }
}

function turns(mode: string, name: string) {
  if (mode === "hidden") return [batch(call("p", "read"))]
  if (mode === "types") return [batch(call("p", name, '{"code":"types"}'))]
  return [batch(call("p", name, '{"code":"save"}')), batch(call("q", name, '{"code":"load"}'))]
}

async function exercise([mode, base, scope]: typeof cases[number]) {
  const events: unknown[] = []
  const provider = codeMode({ executor: executor(events), limits: { wallMs: 1000 } })
  const name = mode === "named" ? "js" : "run_code"
  const replies = turns(mode, name)
  const choice = mode === "forced" ? { toolChoice: { type: "tool", name: "read" } } : {}
  try {
    const f = await fixture({
      runtime: mode === "group",
      def: { ...choice, ...toolsFor(mode),
        experimentalCodeMode: { provider, ...base } },
      session: scope === undefined ? {} : { experimentalCodeMode: scope },
      replies: scope === false ? [] : replies,
    })
    const reply = await f.run()
    const calls = "outcome" in reply ? reply.outcome.toolCalls : reply.report.operationCounts.tool.total
    const tools = f.model.requests.map(r => r.tools?.map(t => t.name))
    return { mode, tools, calls, events }
  } catch (error) {
    return { mode, error: (error as Error).message }
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "program_access.json"), "utf8"))
it("narrows program access without widening model visibility and retains answers within the turn", async () => {
  const rows = []
  for (const entry of cases) rows.push(await exercise(entry))
  expect(rows).toEqual(expected)
})
