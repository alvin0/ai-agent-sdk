import { expect, it } from "vitest"
import { defineTool, runAgent, runTurn, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

const config = { provider: "p", model: "gpt-6-luna" }

function registry() {
  const ran: string[] = []
  const tools = new ToolRegistry()
  const add = (name: string, text: string, act?: () => void) => tools.register(defineTool({
    name, description: text, parameters: { type: "object" }, execute() { ran.push(text); act?.(); return text },
  }))
  const remove = add("second", "old")
  function change() {
    remove()
    add("new", "added")
    add("second", "replaced")
  }
  return { ran, tools, add, change }
}

function listeners(when: string, ran: string[], change: () => void) {
  const hooks = when === "hook" ? { afterToolBatch() { if (ran.length === 1) change() } } : undefined
  const interceptors = when === "policy" ? [{ name: "load", async before() {
    if (!ran.length) change()
    return { kind: "allow" as const }
  } }] : undefined
  return { ...hooks && { hooks }, ...interceptors && { interceptors } }
}

async function exercise(mode: string, when: string) {
  const f = direct(mode === "turn" ? "runTurn" : "runAgent",
    [batch(call("a", "first")), batch(call("b", "second"), call("c", "new"))])
  const { tools, ran, add, change } = registry()
  add("first", "load", when === "tool" ? change : undefined)
  const options = { registry: f.registry, history: f.history, tools, config, ...listeners(when, ran, change) }
  const stream = mode === "turn" ? runTurn(options) : runAgent({ ...options, mode: mode === "deep" ? "deep" : "basic" })
  for await (const event of stream) {
    if (when === "event" && event.type === "tool-result" && ran.length === 1) change()
  }
  return [ran.join(), f.model.requests.map(r => r.tools?.map(t => t.name).join()).join("|")]
}

it("sees changed registrations from tools, hooks, policies and stream consumers", async () => {
  const rows = []
  for (const mode of ["turn", "basic", "deep"]) {
    for (const when of ["tool", "hook", "policy", "event"]) rows.push(await exercise(mode, when))
  }
  expect(rows.map(r => r.join(" ").match(/.{1,78}/g))).toMatchInlineSnapshot(`
    [
      [
        "load,replaced,added second,first|first,new,second|first,new,second",
      ],
      [
        "load,replaced,added second,first|first,new,second|first,new,second",
      ],
      [
        "load,replaced,added second,first|first,new,second|first,new,second",
      ],
      [
        "load,replaced,added second,first|first,new,second|first,new,second",
      ],
      [
        "load,replaced,added second,first|first,new,second|first,new,second",
      ],
      [
        "load,replaced,added second,first|first,new,second|first,new,second",
      ],
      [
        "load,replaced,added second,first|first,new,second|first,new,second",
      ],
      [
        "load,replaced,added second,first|first,new,second|first,new,second",
      ],
      [
        "load,replaced,added second,first,submit_result|first,new,second,submit_result|",
        "first,new,second,submit_result|first,new,second,submit_result|first,new,second",
        ",submit_result",
      ],
      [
        "load,replaced,added second,first,submit_result|first,new,second,submit_result|",
        "first,new,second,submit_result|first,new,second,submit_result|first,new,second",
        ",submit_result",
      ],
      [
        "load,replaced,added second,first,submit_result|first,new,second,submit_result|",
        "first,new,second,submit_result|first,new,second,submit_result|first,new,second",
        ",submit_result",
      ],
      [
        "load,replaced,added second,first,submit_result|first,new,second,submit_result|",
        "first,new,second,submit_result|first,new,second,submit_result|first,new,second",
        ",submit_result",
      ],
    ]
  `)
})

it("reads options and registry methods after the iterator is acquired", async () => {
  const rows = []
  for (const entry of entries) {
    const { model, registry, history, tools } = direct(entry, [batch()])
    const seen = new Set<string>()
    const options = { config, tools, registry, history, system: "before" }
    const run = entry === "runTurn" ? runTurn : runAgent
    const stream = run(options)
    const iterator = stream[Symbol.asyncIterator]()
    options.system = "later"
    const { get, names, schemas } = tools
    tools.get = name => { seen.add("get"); return get.call(tools, name) }
    tools.names = () => { seen.add("names"); return names.call(tools) }
    tools.schemas = () => { seen.add("schemas"); return schemas.call(tools) }
    while (!(await iterator.next()).done) { /* drain */ }
    rows.push([entry, [...seen].sort().join(), model.requests[0]?.system?.startsWith("later")])
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "runTurn",
        "get,names,schemas",
        true,
      ],
      [
        "runAgent",
        "get,names,schemas",
        true,
      ],
    ]
  `)
})
