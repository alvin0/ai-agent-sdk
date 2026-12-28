import { expect, it } from "vitest"
import { createUserMessage, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { defineTool, runTurn } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, fail, fixture, settle, sleep } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

function options(calls: boolean) {
  const { tools, history, model } = direct("runTurn", calls ? [batch(), answer()] : [answer()])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  return { registry, history, tools, config: { provider: "p", model: "gpt-6-luna" } }
}

async function stop(calls: boolean, index: number) {
  const o = options(calls)
  const seen: string[] = []
  for await (const event of runTurn(o)) {
    seen.push(event.type)
    if (seen.length === index) break
  }
  return { seen, history: o.history.entries().map(e => e.event.kind).join(" ") }
}

async function stops(calls: boolean) {
  const { seen } = await stop(calls, -1)
  const stopped: string[] = []
  for (const [index, type] of seen.entries()) {
    const result = await stop(calls, index + 1)
    expect(result.seen).toEqual(seen.slice(0, index + 1))
    stopped.push(type + " > " + result.history)
  }
  return stopped
}

it("stops a direct turn at each event, with and without a tool", async () => {
  expect([await stops(false), await stops(true)]).toMatchInlineSnapshot(`
    [
      [
        "span-start > user user",
        "turn-start > user user",
        "span-start > user user",
        "step-start > user user",
        "text-delta > user assistant user",
        "usage > user assistant user",
        "text-end > user assistant user",
        "span-end > user assistant user",
        "step-end > user assistant user",
        "assistant-message > user assistant user",
        "assistant-text > user assistant user",
        "span-end > user assistant",
        "turn-end > user assistant",
      ],
      [
        "span-start > user user",
        "turn-start > user user",
        "span-start > user user",
        "step-start > user user",
        "usage > user user",
        "span-end > user assistant user",
        "assistant-message > user assistant tool-call tool-result user",
        "span-start > user assistant tool-call tool-result user",
        "tool-call > user assistant tool-call tool-result user",
        "tool-result > user assistant tool-call tool-result user",
        "span-end > user assistant tool-call tool-result user",
        "step-end > user assistant tool-call tool-result user",
        "span-start > user assistant tool-call tool-result user",
        "step-start > user assistant tool-call tool-result user",
        "text-delta > user assistant tool-call tool-result assistant user",
        "usage > user assistant tool-call tool-result assistant user",
        "text-end > user assistant tool-call tool-result assistant user",
        "span-end > user assistant tool-call tool-result assistant user",
        "step-end > user assistant tool-call tool-result assistant user",
        "assistant-message > user assistant tool-call tool-result assistant user",
        "assistant-text > user assistant tool-call tool-result assistant user",
        "span-end > user assistant tool-call tool-result assistant",
        "turn-end > user assistant tool-call tool-result assistant",
      ],
    ]
  `)
})

async function image(entry: typeof entries[number], imagePolicy: string, own: boolean) {
  const { history, model, run } = direct(entry)
  const log: unknown[] = []
  if (own) {
    const configure = history.configureImageRetention.bind(history)
    history.configureImageRetention = input => {
      log.push([input.keepLatest, input.persist])
      configure(input)
    }
  }
  for (let i = 0; i < 2; i++) history.append({ kind: "user", message: createUserMessage({ source: { kind: "user" },
    content: [{ type: "image", source: { kind: "base64", mediaType: "image/png", data: "iVBORw0KGgo=" } }] }) })
  const config = { provider: "p", model: "gpt-6-luna", inputModalities: ["text"] }
  const imageRetention = { keepLatest: 1, persist: "drop-pruned", placeholder: () => "gone" }
  await run({ config, imagePolicy, imageRetention }).catch((error: Error) => { log.push(error.message) })
  const images = (data: unknown) => JSON.stringify(data).match(/"image"|gone/g)
    ?.map(word => word.replaceAll('"', ""))
  return [log, model.requests.length, images(model.requests), images(history.messages())]
}

it("projects images without reconfiguring the caller’s History", async () => {
  const log = []
  for (const entry of entries) for (const policy of ["strict", "project"]) {
    log.push([entry, policy, await image(entry, policy, false), await image(entry, policy, true)])
  }
  expect(log.map(row => JSON.stringify(row))).toMatchInlineSnapshot(`
    [
      "["runTurn","strict",[[],0,null,["image","image"]],[[],0,null,["image","image"]]]",
      "["runTurn","project",[[],1,["gone"],["image","image"]],[[],1,["gone"],["image","image"]]]",
      "["runAgent","strict",[[],0,null,["image","image"]],[[],0,null,["image","image"]]]",
      "["runAgent","project",[[],1,["gone"],["image","image"]],[[],1,["gone"],["image","image"]]]",
    ]
  `)
})

it("gives the session and call ids to the executing tool", async () => {
  const ids: unknown[] = []
  const tools = [defineTool({ name: "t", description: "test", parameters: { type: "object" },
    execute(_, ctx) {
      ids.push([ctx.callId, ctx.toolName, ctx.turn, ctx.step, ctx.runId, ctx.conversationId])
      return 1
    } })]
  const { session } = await fixture({ replies: [batch()], def: { tools } })
  const handle = session.stream("ids")
  for await (const event of handle) void event
  await handle.result
  expect(ids).toEqual([["a", "t", 1, 1, handle.runId, session.conversationId]])
})

it("charges time spent on the retry decision to the original turn", async () => {
  let retries = 0
  const f = await fixture({ replies: [fail(true), answer("final")], session: {
    runtimeLimits: { maxTurnDurationMs: 500 }, hooks: { async onRequestError() {
      retries++
      await sleep(650)
      return "retry"
    } },
  } })
  const response = await settle(f.run())
  expect([retries, response.report.status, f.model.requests.map(r => r.toolChoice)]).toMatchInlineSnapshot(`
    [
      1,
      "success",
      [
        undefined,
        "none",
      ],
    ]
  `)
})

it("skips memory rendering when a context section aborts the step", async () => {
  const control = new AbortController()
  let renders = 0
  const f = await fixture({ control, session: { contextSections: [{ id: "section", resolve() {
    control.abort(Error("section cut off"))
    return { text: "late", revision: "1" }
  } }] } })
  if (!("memory" in f.session)) throw new Error("expected a local session")
  const render = f.session.memory.render.bind(f.session.memory)
  f.session.memory.render = limit => { renders++; return render(limit) }
  const response = await settle(f.run())
  expect(renders).toBe(0)
  expect([response.report.status, f.model.requests.length, response.report.operationCounts.memory.total])
    .toMatchInlineSnapshot(`
      [
        "aborted",
        0,
        1,
      ]
    `)
})

it("ends the root span for a first beforeStep abort", async () => {
  const control = new AbortController()
  const f = await fixture({ control, session: { hooks: { beforeStep() { control.abort(Error("first")) } } } })
  await settle(f.run())
  const root = f.events.find(e => e.type === "span-start")?.trace?.spanId
  expect(root).toBeDefined()
  expect(f.events.filter(e => e.type === "span-end" && e.trace?.spanId === root)
    .map(e => (e as { status?: string }).status)).toMatchInlineSnapshot(`
      [
        "aborted",
      ]
    `)
})
