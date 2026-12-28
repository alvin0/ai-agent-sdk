import { expect, it } from "vitest"
import { createUserMessage, defineAgent } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, runAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { direct, entries, listen } from "./upgrade-direct-fixture"

const config = { provider: "p", model: "gpt-6-luna" }
const definition = (id: string) => defineAgent({ id, instructions: "Answer.", ...config })

function audit(log: string[]) {
  return listen("SessionStart UserPromptSubmit StopFailure SessionEnd", (name, input) => {
    log.push(name === "SessionEnd" ? name + " " + input.reason : name)
  })
}

it("audits refusals on the correct side of agent-start", async () => {
  const rows = []
  const invalid: object[] = [{ mode: "bad" }, { maxTurns: 0 }, { mode: "deep-human-in-loop" },
    { bounds: { maxTotalTokens: -1 } }, { imageRetention: 3 }, { experimentalPrograms: {} }]
  for (const fields of invalid) {
    const { registry, tools, history } = direct("runAgent")
    const log: string[] = []
    try {
      const options = { registry, tools, history, config, lifecycleHooks: audit(log), ...fields }
      for await (const event of runAgent(options)) log.push(event.type)
    } catch (error) { log.push((error as Error).name) }
    rows.push(log.join(", "))
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      "SessionStart, UserPromptSubmit, StopFailure, SessionEnd error, RangeError",
      "SessionStart, UserPromptSubmit, StopFailure, SessionEnd error, RangeError",
      "SessionStart, UserPromptSubmit, StopFailure, SessionEnd error, TypeError",
      "SessionStart, UserPromptSubmit, agent-start, StopFailure, SessionEnd error, RangeError",
      "SessionStart, UserPromptSubmit, agent-start, StopFailure, SessionEnd error, TypeError",
      "SessionStart, UserPromptSubmit, agent-start, StopFailure, SessionEnd error, TypeError",
    ]
  `)
})

it("accepts an unnamed context slot and defaults an unknown definition mode", async () => {
  const rows: (string | string[])[] = []
  for (const entry of entries) {
    const run = direct(entry)
    await run.run({ contextSections: [{ name: "a" }] })
    rows.push(run.events.map(e => e.type))
    await expect(direct(entry).run({ accounting: {} })).rejects.toThrow(/startOperation is not a function/)
  }
  const agent = defineAgent({ ...config, id: "a", instructions: "Answer.", mode: "bad" as never })
  const session = agent.createSession({ registry: direct("runAgent").registry })
  try {
    for await (const event of session.stream("hi")) if (event.type === "agent-start") rows.push(event.mode)
  } finally { await session.close() }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "span-start",
        "turn-start",
        "span-start",
        "step-start",
        "text-delta",
        "usage",
        "text-end",
        "span-end",
        "step-end",
        "assistant-message",
        "assistant-text",
        "span-end",
        "turn-end",
      ],
      [
        "agent-start",
        "span-start",
        "turn-start",
        "span-start",
        "step-start",
        "text-delta",
        "usage",
        "text-end",
        "span-end",
        "step-end",
        "assistant-message",
        "assistant-text",
        "span-end",
        "turn-end",
        "agent-end",
      ],
      "basic",
    ]
  `)
})

it("remembers inspected prompts across failed direct runs on one history", async () => {
  const run = direct("runAgent")
  const log: string[] = []
  run.model.onResolve = () => { throw Error("offline") }
  const options = { lifecycleHooks: audit(log) }
  await run.run(options)
  run.history.append({ kind: "user", message: createUserMessage({ source: { kind: "user" },
    content: [{ type: "text", text: "two" }] }) })
  await run.run(options)
  expect(log).toMatchInlineSnapshot(`
    [
      "SessionStart",
      "UserPromptSubmit",
      "StopFailure",
      "SessionEnd error",
      "SessionStart",
      "UserPromptSubmit",
      "StopFailure",
      "SessionEnd error",
    ]
  `)
})

it("ends admission if skill discovery fails and starts again before the next prompt", async () => {
  const log: string[] = []
  let first = true
  const skills = [{ kind: "skill-provider" as const, id: "k", async list() {
    log.push("list")
    if (first) { first = false; throw Error("offline") }
    return []
  }, async load() { throw Error("unexpected") } }]
  const session = definition("a").createSession({ registry: direct("runAgent").registry,
    lifecycleHooks: audit(log), skills })
  try {
    await expect(session.run("one")).rejects.toThrow("offline")
    await session.run("two")
  } finally { await session.close() }
  expect(log).toMatchInlineSnapshot(`
    [
      "SessionStart",
      "list",
      "SessionEnd error",
      "SessionStart",
      "list",
      "UserPromptSubmit",
      "SessionEnd close",
    ]
  `)
})

it("resolves the model around turn-start on a second unanswered request", async () => {
  const { registry, model } = direct("runAgent")
  const log: string[] = []
  model.onResolve = () => { log.push("resolve"); throw Error("offline") }
  const session = definition("a").createSession({ registry, lifecycleHooks: audit(log) })
  try {
    for (const input of ["one", "two"]) await session.run(input, { onEvent(event) {
      if (event.type === "turn-start" || event.type === "agent-start") log.push(event.type)
    } })
  } finally { await session.close() }
  expect(log).toMatchInlineSnapshot(`
    [
      "SessionStart",
      "UserPromptSubmit",
      "agent-start",
      "turn-start",
      "resolve",
      "StopFailure",
      "SessionEnd error",
      "SessionStart",
      "UserPromptSubmit",
      "agent-start",
      "resolve",
      "turn-start",
      "resolve",
      "StopFailure",
      "SessionEnd error",
    ]
  `)
})

it("stops reading at an invalid model chunk without an event observer", async () => {
  const run = direct("runAgent", [[{ type: "text-start", index: 0 } as never,
    { type: "text-delta", index: 0, text: "ignored" }]], true)
  const log: string[] = []
  run.model.beforeChunk = chunk => log.push(chunk.type)
  const session = definition("a").createSession({ registry: run.registry })
  try { await session.run("hi") } finally { await session.close() }
  expect(log).toMatchInlineSnapshot(`
    [
      "text-start",
    ]
  `)
})

it("counts unobserved lead returns and joins before the next subscription", async () => {
  const { registry } = direct("runAgent")
  const team = createManagedAgentTeam({ registry, lead: definition("l"), workerTemplate: definition("w") })
  const log: number[] = []
  try {
    await team.run("one")
    log.push(team.team.snapshot().sequence)
    const off = team.team.subscribe(event => { if ("sequence" in event) log.push(event.sequence) })
    await team.run("two")
    off()
    log.push(team.team.snapshot().sequence)
  } finally { await team.dispose() }
  expect(log).toMatchInlineSnapshot(`
    [
      5,
      6,
      7,
      8,
      9,
      10,
      10,
    ]
  `)
})

it("ends a failed list even without a prompt subscription", async () => {
  const log: string[] = []
  const lifecycleHooks = listen("SessionStart StopFailure SessionEnd", (name, input) => {
    log.push(name === "SessionEnd" ? name + " " + input.reason : name)
  })
  const skills = [{ kind: "skill-provider" as const, id: "k", async list() { throw Error("offline") },
    async load() { throw Error("unexpected") } }]
  const session = definition("a").createSession({ registry: direct("runAgent").registry, lifecycleHooks, skills })
  try {
    await expect(session.run("one")).rejects.toThrow("offline")
    await expect(session.run("two")).rejects.toThrow("offline")
  } finally { await session.close() }
  expect(log).toMatchInlineSnapshot(`
    [
      "SessionStart",
      "SessionEnd error",
      "SessionStart",
      "SessionEnd error",
    ]
  `)
})
