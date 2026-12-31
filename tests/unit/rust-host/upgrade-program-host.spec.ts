import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { fixture } from "./upgrade-fixture"
import { ToolCallId } from "@alvin0/ai-agent-sdk-core"
import { createCodeModeTool, experimentalMcpCodeTools } from "@alvin0/ai-agent-sdk-code-mode"
import { defineTool, experimentalCreateProgramHost } from "@alvin0/ai-agent-sdk-core/tools"

async function run(mode: string) {
  const events: unknown[] = []
  let handle = ""
  const child = defineTool({
    name: "read", description: "read", parameters: { type: "object" },
    experimentalOutputSchema: { type: mode === "mismatch" ? "string" : "integer" },
    execute(_, { turn, step, logger }) {
      events.push(["body", turn, step])
      logger?.info("read", { step })
      return 17
    },
  })
  const code = createCodeModeTool({
    description: "Read data", name: "search",
    executor: { id: "fixture", async execute(request, bridge) {
      if (request.code === "check") {
        events.push(["retained", bridge.load(handle).ok])
      } else {
        const result = await bridge.call("read", {}, { retain: true })
        if (result.ok) handle = result.handle ?? ""
        events.push(["child", result.ok ? [result.value, result.schema] : result.code])
        const more = await bridge.call("read", {})
        events.push(["more", more.ok ? more.value : more.code])
      }
      return { logs: [], result: request.code }
    } },
  })
  const host = experimentalCreateProgramHost(code, {
    tools: [child], allow: ["read"], maxCalls: 1,
    logger: {
      child() { return this },
      trace() {}, debug() {}, warn() {}, error() {}, fatal() {},
      info(message, fields) { events.push(["log", message, fields?.step]) },
    },
    interceptors: [{
      name: "guard",
      async before(input, next) {
        events.push(["before", input.toolName])
        if (input.toolName === "read") return { kind: "ask", reason: "check" }
        return next()
      },
    }],
    approvals: { async request() {
      events.push("approval")
      return mode === "deny" ? "deny" : "allow"
    } },
  })
  const snapshot = host.snapshot(new AbortController().signal)
  for (const source of ["start", "check"]) {
    const result = await snapshot.run({ code: source }, {
      turn: 3, step: 4, callId: ToolCallId(source), signal: new AbortController().signal,
      toolName: code.name, addContext() {}, concludeTurn() {},
    })
    events.push(["parent", result.isError ? result.error.code : result.value])
  }
  return { mode, catalog: snapshot.descriptors().map(t => [t.name, t.output, t.outputSchema]), events }
}

async function mcp(description: string) {
  const catalog = experimentalMcpCodeTools({
    description, allow: ["read"], maxCalls: 1,
    tools: [defineTool({ name: "read", description: "read", parameters: { type: "object" }, execute: () => 17 })],
    executor: { id: "fixture", async execute(request, bridge) {
      if (request.code === "fail") return { logs: [], error: { code: "GUEST", message: "guest failed" } }
      const result = await bridge.call("read", {})
      return { logs: ["log"], result: result.ok ? result.value : result.code }
    } },
  })
  const tool = catalog.get("code")
  const [schema] = catalog.schemas()
  if (!schema || !tool) throw Error("missing code")
  const events: unknown[] = []
  for (const code of ["start", "fail"]) {
    try {
      events.push(await tool.execute({ code }, { toolName: "code", callId: ToolCallId(code),
        signal: new AbortController().signal, turn: 1, step: 1, addContext() {}, concludeTurn() {} }))
    } catch (error) {
      events.push([(error as { code?: string }).code, (error as Error).message])
    }
  }
  return { events, description: schema.description.slice(description.length), types: schema.parameters.description }
}

function defined(name: string, types = true) {
  return createCodeModeTool({
    name, ...types ? {} : { types: false as const },
    executor: { id: "fixture", async execute() { return { logs: [], result: 17 } } },
  })
}

async function admission(mode: string) {
  const count = mode === "many" ? 17 : 2
  const names = Array.from({ length: count }, (_, i) => "p" + String(i))
  const first = mode === "nested" ? ["p1"] : []
  const programs = names.map((name, i) => ({
    tool: mode === "duplicate" ? "p0" : name, allow: i === 0 ? first : [], maxCalls: 1,
  }))
  try {
    const f = await fixture({ def: { tools: names.map(name => defined(name)) },
      session: { experimentalPrograms: programs } })
    await f.run()
    return "accepted"
  } catch (error) {
    return (error as Error).message
  }
}

async function declarations(types: boolean) {
  const tools = [defined("p0", types),
    defineTool({ name: "read", description: "read", parameters: { type: "object" }, execute: () => 17 })]
  const f = await fixture({ def: { tools },
    session: { experimentalPrograms: [{ tool: "p0", allow: ["read"], maxCalls: 1 }] } })
  await f.run()
  return JSON.stringify(f.model.requests[0]?.messages).includes("declare const tools")
}

async function sample() {
  return { hosts: [await run("allow"), await run("deny"), await run("mismatch")],
    grants: [await admission("duplicate"), await admission("nested"), await admission("many")],
    declarations: [await declarations(true), await declarations(false)],
    mcp: [await mcp("Read data"), await mcp("語".repeat(5461))] }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "program_host.json"), "utf8"))
it("schedules standalone programs with approval, a fresh result store and a fresh allowance", async () => {
  expect(await sample()).toEqual(expected)
})
