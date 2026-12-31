import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelRegistry, createTextMessage } from "@alvin0/ai-agent-sdk-core"
import { History, ToolRegistry, defineTool, runTurn } from "@alvin0/ai-agent-sdk-core/agent"
import { Script, answer, batch, call, fixture, settle, sleep } from "./upgrade-fixture"
import { gate } from "./team-script-fixture"

async function pair(kind: "parallel" | "busy" | "background" | "other" | "matching" | "permission" | "approve") {
  const log: string[] = []
  const second = gate()
  let busy = false, overlap = false
  const ordered = defineTool({
    name: "ordered", description: "Observe scheduling.", parameters: { type: "object" },
    parse(value) {
      const { id } = value as { id: number }
      log.push("parse" + id)
      return { id }
    },
    isConcurrencySafe({ id }) {
      log.push("classify" + id)
      return kind !== "busy" || !busy
    },
    async execute({ id }) {
      log.push("start" + id)
      if (id === 1) {
        busy = true
        await Promise.race([second.passed(), sleep(250)])
        busy = false
      } else {
        overlap = busy
        second.open()
      }
      return id
    },
  })
  const event = kind === "permission" ? "PermissionRequest" : "PreToolUse"
  const background = kind === "background"
  const matcher = kind === "matching" ? /^ordered$/ : /^other$/
  const rule = background ? { async: true } : { matcher }
  const lifecycleHooks = { [event]: [{ ...rule, handler() { return {} } }] }
  const interceptors = [{ name: "test", before() { return { kind: "ask", reason: "check" } } }]
  const approvals = { async request() { log.push("approve"); return "allow" } }
  function options() {
    if (kind === "approve") return { interceptors, approvals }
    if (kind === "parallel" || kind === "busy") return {}
    return { lifecycleHooks }
  }
  const f = await fixture({ replies: [batch(call("a", "ordered", '{"id":1}'), call("b", "ordered", '{"id":2}')),
    answer()], def: { tools: [ordered] }, session: options() })
  await f.run()
  const results = f.events.filter(e => e.type === "tool-result").map(e => e.result?.error?.code ?? "ok")
  return { log, overlap, results }
}

async function cancel(safe: boolean, count = 2) {
  const trace: string[] = []
  const control = new AbortController()
  const ordered = defineTool({
    name: "ordered", description: "Observe cancellation.", parameters: { type: "object" },
    parse(value) {
      const { id } = value as { id: number }
      trace.push("parse" + id)
      return { id }
    },
    isConcurrencySafe({ id }) {
      trace.push("classify" + id)
      return id === 1 || safe
    },
    execute({ id }) {
      trace.push("start" + id)
      control.abort(new Error("stop"))
      return id
    },
  })
  const calls = Array.from({ length: count }, (_, i) => call("c" + i, "ordered", JSON.stringify({ id: i + 1 })))
  const f = await fixture({ control, replies: [batch(...calls)], def: { tools: [ordered] } })
  await settle(f.run())
  const events = f.events.filter(e => ["tool-call", "tool-result"].includes(e.type)).map(e => e.type)
  return { trace, events }
}

async function repeated() {
  const trace: string[] = []
  const control = new AbortController()
  const registry = new ModelRegistry()
  const tools = new ToolRegistry()
  const history = new History()
  history.append({ kind: "user", message: createTextMessage("do it") })
  tools.register(defineTool({
    name: "ordered", description: "Dispatch order.", parameters: { type: "object" },
    parse(args) { return args as { id: number } },
    isConcurrencySafe({ id }) { trace.push("classify" + id); return true },
    execute({ id }) { trace.push("start" + id); return { id } },
  }))
  registry.registerAdapter(["p"], new Script([batch(call("a", "ordered", '{"id":1}')),
    batch(call("b", "ordered", '{"id":1}'), call("c", "ordered", '{"id":2}')), answer()]))
  const config = { provider: "p", model: "gpt-6-luna" }
  const bounds = { repeatToolWarningAt: 2, repeatToolLimit: 2, toolCycleWarningAt: 8, toolCycleLimit: 9 }
  for await (const event of runTurn({ registry, config, history, tools, bounds, signal: control.signal })) {
    if (event.type === "tool-call" && event.call.callId === "b") control.abort()
  }
  const results = history.entries().map(({ event }) => event).filter(e => e.kind === "tool-result")
  return { trace, codes: results.map(e => e.result.isError ? e.result.error.code : "ok") }
}

async function sample() {
  return { repeated: await repeated(), parallel: await pair("parallel"),
    busy: await pair("busy"), approve: await pair("approve"),
    background: await pair("background"), other: await pair("other"),
    permission: await pair("permission"), matching: await pair("matching"),
    together: await cancel(true), alone: await cancel(false), full: await cancel(true, 10) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("classifies each sibling after dispatch and only serializes hooks that can rewrite it", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "tool_admission.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
