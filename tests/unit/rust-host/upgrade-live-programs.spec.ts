import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineTool, experimentalNestedToolPort, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { direct, entries } from "./upgrade-direct-fixture"
import { answer, batch, call, tool } from "./upgrade-fixture"

type Entry = typeof entries[number]

function search(execute: () => string) {
  return defineTool({ name: "search", description: "search", parameters: { type: "object" },
    isConcurrencySafe: () => false, execute })
}

async function exercise(entry: Entry, mode: string, nested: boolean) {
  const events: unknown[] = []
  const tools = new ToolRegistry()
  const register = (label: string) => tools.register(search(() => {
    events.push(label)
    return label
  }))
  const change = () => {
    remove?.()
    if (mode !== "remove") register("new")
    events.push("changed")
    return 1
  }
  tools.register(tool(change, "edit"))
  const remove = mode === "add" ? undefined : register("old")
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(request, bridge) {
    events.push(request.catalog.map(t => t.name))
    const reply = await bridge.call("search", {})
    events.push(reply.ok ? reply.value : reply.code)
    return { logs: [], result: 1 }
  } } })
  const experimentalPrograms = nested ? [{ tool: code.name, allow: ["search"], maxCalls: 2 }] : []
  if (nested) tools.register(code)
  const next = nested ? call("a", code.name, '{"code":"go"}') : call("a", "search")
  const f = direct(entry, [batch(call("e", "edit"), next), answer()])
  await f.run({ tools, experimentalPrograms })
  return [entry, mode, nested, events, f.events.filter(e => e.type === "tool-result")
    .map(e => e.result?.error?.code ?? null)]
}

async function retained(entry: Entry, change: string) {
  const events: unknown[] = []
  const tools = new ToolRegistry()
  const earlier = tools.register(tool(() => 1, "earlier"))
  let handle = ""
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(request, bridge) {
    if (request.code === "save") {
      const reply = await bridge.call("search", {}, { retain: true })
      if (reply.ok) handle = reply.handle ?? ""
      events.push([reply.ok, Boolean(handle)])
    } else {
      const loaded = bridge.load(handle)
      events.push(loaded.ok ? loaded.value : loaded.code)
    }
    return { logs: [], result: 1 }
  } } })
  tools.register(code)
  const owner = tools.register(search(() => "retained"))
  const f = direct(entry, [batch(call("s", code.name, '{"code":"save"}')),
    batch(call("l", code.name, '{"code":"load"}')), answer()])
  const hooks = { afterToolBatch() {
    if (events.length !== 1) return
    if (change === "earlier") earlier()
    if (change === "owner") {
      owner()
      tools.register(search(() => "other"))
    }
  } }
  await f.run({ tools, hooks, experimentalPrograms: [{ tool: code.name, allow: ["search"], maxCalls: 2 }] })
  return [entry, change, events]
}

async function inside(entry: Entry, moment: string) {
  const events: unknown[] = []
  const tools = new ToolRegistry()
  const remove = tools.register(search(() => {
    events.push("child")
    if (moment === "return") replace()
    return "old"
  }))
  function replace() {
    remove()
    tools.register(search(() => { events.push("replacement"); return "new" }))
  }
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
    if (moment === "before") replace()
    const result = await bridge.call("search", {}, { retain: true })
    events.push(result.ok ? result.value : result.code)
    if (moment === "load" && result.ok && result.handle) {
      replace()
      const loaded = bridge.load(result.handle)
      events.push(loaded.ok ? loaded.value : loaded.code)
    }
    return { logs: [], result: "done" }
  } } })
  tools.register(code)
  const f = direct(entry, [batch(call("a", code.name, '{"code":"go"}')), answer()])
  await f.run({ tools, experimentalPrograms: [{ tool: code.name, allow: ["search"], maxCalls: 2 }] })
  return [entry, moment, events]
}

async function retain(large: boolean) {
  const f = direct("runTurn", [batch(call("r", "owner")), answer()])
  const events: unknown[] = []
  const tools = new ToolRegistry()
  tools.register(defineTool({ name: "read", description: "read", parameters: { type: "object" },
    execute() { return large ? "x".repeat(1_100_000) : "kept" } }))
  tools.register(defineTool({ name: "owner", description: "program", parameters: { type: "object" },
    async execute(_, context) {
      const port = experimentalNestedToolPort(context)!
      const read = await port.call("read", {}, { retain: true })
      const handle = Reflect.get(read, "handle") as string
      events.push([read.ok, handle === undefined])
      const result = port.load(handle)
      events.push(result.ok ? result.value : result.code, port.release(handle), port.release(handle))
      const after = port.load(handle)
      events.push(after.ok ? after.value : after.code)
      return 3
    } }))
  await f.run({ tools, experimentalPrograms: [{ tool: "owner", allow: ["read"], maxCalls: 1 }] })
  return events
}

async function preparation(entry: Entry, mode: string) {
  const events: string[] = []
  const tools = new ToolRegistry()
  let classified = () => {}
  const barrier = new Promise<void>(resolve => { classified = resolve })
  const item = (name: string, execute: () => Promise<string> | string) => defineTool({
    name, description: name, parameters: { type: "object" }, execute,
    isConcurrencySafe: () => {
      events.push("classify " + name)
      if (name === "check") classified()
      return name === "edit"
    },
  })
  tools.register(item("edit", async () => {
    if (mode === "classified") await barrier
    remove()
    tools.register(item("check", () => { events.push("new"); return "new" }))
    events.push("change")
    return "changed"
  }))
  const remove = tools.register(item("check", () => { events.push("old"); return "old" }))
  if (mode === "override") tools.names = tools.names.bind(tools)
  const catalog = mode === "filtered" ? tools.view({ deny: [] }) : tools
  const f = direct(entry, [batch(call("a", "edit"), call("b", "check")), answer()])
  await f.run({ tools: catalog })
  return [entry, mode, events]
}

async function sample() {
  const rows = []
  for (const entry of entries) {
    for (const mode of ["remove", "replace", "add"]) {
      rows.push(await exercise(entry, mode, false), await exercise(entry, mode, true))
    }
    for (const mode of ["filtered", "override", "classified"]) rows.push(await preparation(entry, mode))
    for (const moment of ["before", "return", "load"]) rows.push(await inside(entry, moment))
    for (const mode of ["same", "earlier", "owner"]) rows.push(await retained(entry, mode))
  }
  return { rows, refused: await retain(true), retained: await retain(false) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("resolves live registrations at call time and keeps values only for the original owner", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "live_programs.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
