import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { filterToolsByDepth, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, tool } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const config = { provider: "p", model: "gpt-6-luna" }

function failure(act: () => unknown) {
  try { act() }
  catch (error) {
    if (!(error instanceof Error) || !("code" in error)) throw error
    return [error.code, error.message]
  }
  throw Error("accepted invalid registry operation")
}

function row(name: string, safe = false) {
  return { name, description: name, parameters: { type: "object" }, isConcurrencySafe: () => safe, execute: () => 1 }
}

function registry() {
  const tools = new ToolRegistry()
  const remove = tools.registerAll([row("a", true), row("b")])
  const deny = tools.view({ deny: ["b"] })
  const allow = tools.view({ allow: ["b", "a"], deny: ["b"] })
  const duplicate = failure(() => tools.registerAll([row("c"), row("a")]))
  const unknown = failure(() => tools.view({ deny: ["c"] }))
  const before = [tools.names(), deny.names(), allow.names()]
  const modes = ["a", "b", "missing"].map(name => [tools.executionMode(name, {}), deny.executionMode(name, {})])
  tools.register(tool(undefined, "d"))
  const live = [deny.names(), allow.names()]
  remove()
  tools.register(tool(undefined, "a"))
  remove()
  const depth = ["spawn_agent", "d", "spawn_agents", "close_agent"].map(name => ({ name }))
  return { before, live, modes, after: tools.names(), filtered: deny.schemas().map(s => s.name),
    duplicate, unknown, depth: [false, true].map(child => filterToolsByDepth(depth, {}, child).map(t => t.name)) }
}

async function directRun(entry: typeof entries[number], together: boolean) {
  const first = call("1", "load")
  const second = call("2", "next")
  const turns = together ? [batch(first, second)] : [batch(first), batch(second)]
  const { model, run } = direct(entry, [...turns, answer("done")])
  const tools = new ToolRegistry()
  const calls: string[] = []
  const remove = tools.register(tool(() => calls.push("old"), "next"))
  tools.register(tool(() => {
    remove()
    tools.register(tool(() => calls.push("replacement"), "next"))
    return calls.push("load")
  }, "load"))
  await run({ config, tools })
  return { calls, requests: model.requests.map(r => r.tools?.map(t => t.name)) }
}

async function steering(entry: typeof entries[number]) {
  const { history, model, run } = direct(entry, [batch(), answer("settled")])
  const tools = new ToolRegistry()
  tools.register(tool(() => {
    const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "late" }] })
    history.append({ kind: "user", message })
    return 1
  }))
  const result = await run({ config, tools })
  const prompts = model.requests.map(r => r.messages.filter(m => m.role === "user").flatMap(m =>
    m.content.flatMap(part => part.type === "text" ? [part.text] : [])))
  if (!result || !("text" in result)) throw Error("missing turn text")
  return { prompts, text: result.text }
}

async function sampling(entry: typeof entries[number]) {
  const { model, run } = direct(entry, [answer()])
  await run({ config: { ...config, temperature: 0, topP: 0.75, stop: ["first", "last"], maxTokens: 32 } })
  const [request] = model.requests
  return { temperature: request?.temperature?.toString(), topP: request?.topP, stop: request?.stop,
    maxTokens: request?.maxTokens }
}

async function selection(entry: typeof entries[number]) {
  const cases = []
  for (const toolChoice of ["none", "auto", "required", { type: "tool", name: "t" }]) {
    const { model, run } = direct(entry, [answer()])
    await run({ config, toolChoice })
    const request = model.requests[0]
    cases.push({ choice: request?.toolChoice, tools: request?.tools?.map(t => t.name) ?? [] })
  }
  return cases
}

it("keeps catalog views live, registration atomic and direct choices request-local", async () => {
  const actual = { steering: await Promise.all(entries.map(steering)),
    registry: registry(), runs: await Promise.all(entries.map(e => directRun(e, false))),
    grouped: await Promise.all(entries.map(e => directRun(e, true))),
    sampling: await Promise.all(entries.map(sampling)), selection: await Promise.all(entries.map(selection)) }
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "direct_catalog.json"), "utf8"))
  expect(actual).toEqual(expected)
})
