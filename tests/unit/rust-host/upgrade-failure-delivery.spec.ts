import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { ToolError } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, fail, Script, tool } from "./upgrade-fixture"

async function failure(mode: "tool" | "fatal" | "request", stream: boolean) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([mode === "request" ? fail() : batch()]))
  const events: string[] = []
  const log: string[] = []
  const observe = ({ type }: { type: string }) => {
    if (["tool-result", "span-end", "step-end"].includes(type)) events.push(type)
  }
  function heard(name: string) {
    return () => { log.push(name + " " + events.join(" ")) }
  }
  const broken = tool(() => {
    if (mode === "fatal") throw ToolError.fatal("stop", "FATAL")
    throw new Error("failed")
  })
  const agent = defineAgent({ id: "a", instructions: "Answer.", provider: "p", model: "gpt-6-luna", tools: [broken] })
  const hooks = { afterToolBatch: heard("batch"), onRequestError: heard("request"), onTurnEnd: heard("end") }
  const lifecycleHooks = {
    PostToolBatch: [{ handler: heard("post") }], StopFailure: [{ handler: heard("failure") }],
    SessionEnd: [{ handler: heard("closed") }],
  }
  const session = agent.createSession({ registry, ...({ hooks, lifecycleHooks } as object) })
  try {
    if (stream) for await (const event of session.stream("hi")) observe(event)
    else await session.run("hi", { onEvent: observe })
  } catch (error) {
    log.push((error as Error).message)
  } finally {
    await session.close()
  }
  return log
}

it("delivers pending results and closes the trace before the corresponding failure hooks", async () => {
  const seen = []
  for (const mode of ["tool", "fatal", "request"] as const) {
    seen.push([mode, await failure(mode, false), await failure(mode, true)])
  }
  expect(seen).toMatchInlineSnapshot(`
    [
      [
        "tool",
        [
          "batch span-end tool-result",
          "post span-end tool-result",
          "end span-end tool-result span-end step-end span-end step-end",
          "closed span-end tool-result span-end step-end span-end step-end span-end",
        ],
        [
          "batch span-end tool-result",
          "post span-end tool-result",
          "end span-end tool-result span-end step-end span-end step-end",
          "closed span-end tool-result span-end step-end span-end step-end span-end",
        ],
      ],
      [
        "fatal",
        [
          "failure span-end tool-result span-end span-end",
          "closed span-end tool-result span-end span-end",
          "stop",
        ],
        [
          "failure span-end tool-result span-end span-end",
          "closed span-end tool-result span-end span-end",
          "stop",
        ],
      ],
      [
        "request",
        [
          "request span-end",
          "end span-end step-end",
          "failure span-end step-end span-end",
          "closed span-end step-end span-end",
        ],
        [
          "request span-end",
          "end span-end step-end",
          "failure span-end step-end span-end",
          "closed span-end step-end span-end",
        ],
      ],
    ]
  `)
})
