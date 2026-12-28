import { inspect } from "node:util"
import { expect, it } from "vitest"
import { ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { runAgent, runTurn, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call, fixture, Script, sleep, tool } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

function handoff(entry: typeof entries[number]) {
  const log: string[] = []
  const first = batch(call("a", "t"), call("b", "u"))
  first.unshift({ type: "text-delta", index: 2, text: "a" }, { type: "text-delta", index: 2, text: "b" })
  const model = new Script([() => { log.push("request"); return first }], true)
  let deltas = 0
  model.beforeChunk = chunk => {
    if (chunk.type === "text-delta" && ++deltas === 2) log.push("chunk")
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const tools = new ToolRegistry()
  for (const name of ["t", "u"]) tools.register(tool(async () => {
    log.push(name)
    await sleep(3)
    log.push(name + " done")
    return 1
  }, name, true))
  let steps = 0
  const hooks = { beforeStep() {
    if (++steps === 2) log.push("next")
    return { kind: "proceed" as const }
  } }
  const config = { provider: "p", model: "gpt-6-luna" }
  const stream = (entry === "runTurn" ? runTurn : runAgent)({
    registry, history: direct(entry).history, tools, hooks, config,
  })
  return { stream, log }
}

async function progress(entry: typeof entries[number]) {
  const { stream, log } = handoff(entry)
  const rows = []
  for await (const event of stream) {
    if (!["step-start", "text-delta", "tool-call", "tool-result", "step-end"].includes(event.type)) continue
    await sleep(45)
    rows.push([event.type, log.join(",")])
    if (event.type === "step-end") break
  }
  return rows
}

it("resumes work up to the next handoff while the consumer handles the event", async () => {
  const rows = [await progress("runTurn"), await progress("runAgent")]
  expect(inspect(rows, { depth: null, breakLength: 84 })).toMatchInlineSnapshot(`
    "[
      [
        [ 'step-start', 'request' ],
        [ 'text-delta', 'request,chunk' ],
        [ 'text-delta', 'request,chunk' ],
        [ 'tool-call', 'request,chunk,t,t done' ],
        [ 'tool-call', 'request,chunk,t,t done,u,u done' ],
        [ 'tool-result', 'request,chunk,t,t done,u,u done' ],
        [ 'tool-result', 'request,chunk,t,t done,u,u done' ],
        [ 'step-end', 'request,chunk,t,t done,u,u done,next' ]
      ],
      [
        [ 'step-start', 'request,chunk' ],
        [ 'text-delta', 'request,chunk' ],
        [ 'text-delta', 'request,chunk' ],
        [ 'tool-call', 'request,chunk,t,t done' ],
        [ 'tool-call', 'request,chunk,t,t done,u,u done' ],
        [ 'tool-result', 'request,chunk,t,t done,u,u done' ],
        [ 'tool-result', 'request,chunk,t,t done,u,u done' ],
        [ 'step-end', 'request,chunk,t,t done,u,u done,next' ]
      ]
    ]"
  `)
})

it.each(entries)("%s stops at the chat span before the first request", async entry => {
  const { stream, log } = handoff(entry)
  for await (const event of stream) {
    if (event.type === "span-start" && event.kind === "chat") break
  }
  expect(log).toMatchInlineSnapshot(`[]`)
})

it("keeps the submitted prompt as the objective when a callback injects another message", async () => {
  const f = await fixture({ session: {
    lifecycleHooks: { UserPromptSubmit: [{ handler() { f.session.inject("INJ") } }] },
  } })
  await f.run()
  const messages = JSON.stringify(f.model.requests[0]?.messages)
  expect(messages.match(/original-objective\].{0,14}/)?.[0])
    .toMatchInlineSnapshot(`"original-objective]: \\"hi\\"\\n</ta"`)
})
