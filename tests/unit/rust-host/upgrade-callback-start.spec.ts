import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, runAgent, runTurn, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call, Script, tool } from "./upgrade-fixture"
import { direct } from "./upgrade-direct-fixture"

function callbacks(async: boolean) {
  let steps = 0, notes = 0
  const seen: string[] = []
  const observe = (event: { type: string }) => {
    if (event.type === "turn-start") seen.push("steps " + steps)
    if (event.type === "tool-call") seen.push("notes " + notes)
  }
  const before = () => { notes++; return { kind: "allow" as const } }
  const step = () => { steps++; return { kind: "proceed" as const } }
  const options = { hooks: { beforeStep: async ? async () => step() : step },
    interceptors: [{ name: "i", before: async ? async () => before() : before }] }
  return { options: options as object, observe, seen }
}

async function delivery(mode: "run" | "stream" | "lead" | "runAgent" | "runTurn", async: boolean) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([batch(call("a"), call("b"))]))
  const { options, observe, seen } = callbacks(async)
  const config = { provider: "p", model: "gpt-6-luna" }
  const spec = { instructions: "Answer.", ...config, tools: [tool()] }
  const agent = defineAgent({ id: "a", ...spec })
  if (mode === "lead") {
    const team = createManagedAgentTeam({ registry, lead: agent, workerTemplate: defineAgent({ id: "w", ...spec }),
      leadSessionOptions: options })
    try { await team.run("hi", { onEvent: observe }) } finally { await team.dispose() }
  } else if (mode === "run" || mode === "stream") {
    const session = agent.createSession({ registry, ...options })
    try {
      if (mode === "run") await session.run("hi", { onEvent: observe })
      else for await (const event of session.stream("hi")) observe(event)
    } finally { await session.close() }
  } else {
    const tools = new ToolRegistry()
    tools.register(tool())
    const stream = (mode === "runAgent" ? runAgent : runTurn)({
      history: direct(mode).history, config, registry, tools, ...options,
    })
    for await (const event of stream) observe(event)
  }
  return seen.join(", ")
}

it("shows the application writes already made at the handoff of each event", async () => {
  const order = []
  for (const mode of ["run", "stream", "lead", "runAgent", "runTurn"] as const) {
    order.push([mode, await delivery(mode, false), await delivery(mode, true)])
  }
  expect(order).toMatchInlineSnapshot(`
    [
      [
        "run",
        "steps 1, notes 1, notes 2",
        "steps 1, notes 1, notes 2",
      ],
      [
        "stream",
        "steps 1, notes 1, notes 2",
        "steps 1, notes 1, notes 2",
      ],
      [
        "lead",
        "steps 1, notes 1, notes 2",
        "steps 1, notes 1, notes 2",
      ],
      [
        "runAgent",
        "steps 1, notes 1, notes 2",
        "steps 1, notes 1, notes 2",
      ],
      [
        "runTurn",
        "steps 0, notes 1, notes 2",
        "steps 0, notes 1, notes 2",
      ],
    ]
  `)
})
