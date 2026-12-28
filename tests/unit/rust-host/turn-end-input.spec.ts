import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "../../../packages/core/src/index.ts"
import { defineAgent, defineHooks } from "../../../packages/core/src/agent/index.ts"

// A message that arrives while the agent writes its last answer, or while a hook decides about that answer.
// The hooks see the answer first. These rules come from the TypeScript implementation, and this file passes
// on its sources too.
type When = "model" | "Stop" | "onTurnEnd" | "beforeCompletion"
type Hooks = Readonly<Record<string, (text: string) => unknown>>
const CHECK = "Self-check required"
const pass = () => undefined

async function steer(when: When, { mode = "basic", hooks = {} }: { mode?: "basic" | "deep"; hooks?: Hooks } = {}) {
  const log: string[] = []
  let arrives = () => {}
  const at = (place: string) => { if (place === when) { arrives(); arrives = () => {} } }
  class Model extends ModelAdapter {
    override async *stream({ messages }: GenerateOptions): AsyncGenerator<StreamChunk> {
      const start = messages.findLastIndex(message => message.role === "assistant") + 1
      const input = messages.slice(start).flatMap(message => typeof message.content === "string" ? [message.content]
        : message.content.map(block => block.type === "text" ? block.text : block.type))
      log.push("model: " + input.filter(text => !text.startsWith("<task-memory>"))
        .map(text => text.startsWith(CHECK) ? CHECK : text).join(" | "))
      const answer = `answer ${String(log.filter(line => line.startsWith("model")).length)}`
      at("model")
      yield { type: "text-delta", index: 0, text: answer }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new Model())
  const { Stop, ...turn } = hooks
  const watched = Object.fromEntries(Object.entries(turn).map(([name, decide]) => [name,
    ({ outcome }: { outcome: { text: string } }) => {
      log.push(`${name}: ${outcome.text}`)
      at(name)
      return decide(outcome.text)
    }]))
  const lifecycleHooks = Stop && defineHooks({ Stop: [{ handler: ({ lastAssistantMessage }) => {
    log.push(`Stop: ${lastAssistantMessage}`)
    at("Stop")
    return Stop(lastAssistantMessage) as undefined
  } }] })
  const session = defineAgent({ id: "agent", provider: "offline", model: "gpt-6-luna", mode,
    instructions: "Answer.", compaction: false }).createSession({ registry, hooks: watched, ...lifecycleHooks && { lifecycleHooks } })
  arrives = () => { session.inject("More.") }
  const response = await session.run("Go.")
  return { log, response, session }
}

it.each<[string, Parameters<typeof steer>, readonly string[]]>([
  ["without a hook", ["model"], ["model: Go.", "model: More."]],
  ["with a hook at the end of the turn", ["model", { hooks: { onTurnEnd: pass } }],
    ["model: Go.", "onTurnEnd: answer 1", "model: More.", "onTurnEnd: answer 2"]],
  ["with a hook before the completion", ["model", { hooks: { beforeCompletion: pass, onTurnEnd: pass } }],
    ["model: Go.", "beforeCompletion: answer 1", "model: More.", "beforeCompletion: answer 2", "onTurnEnd: answer 2"]],
  ["with a Stop hook", ["model", { hooks: { Stop: pass, onTurnEnd: pass } }],
    ["model: Go.", "Stop: answer 1", "model: More.", "Stop: answer 2", "onTurnEnd: answer 2"]],
  ["while the Stop hook works", ["Stop", { hooks: { Stop: pass } }],
    ["model: Go.", "Stop: answer 1", "model: More.", "Stop: answer 2"]],
  ["while the hook at the end works", ["onTurnEnd", { hooks: { onTurnEnd: pass } }],
    ["model: Go.", "onTurnEnd: answer 1", "model: More.", "onTurnEnd: answer 2"]],
  ["behind the self-check of the deep mode", ["model", { mode: "deep" }],
    ["model: Go.", `model: ${CHECK} | More.`, `model: ${CHECK}`]],
  ["behind the self-check, with a hook", ["model", { mode: "deep", hooks: { onTurnEnd: pass } }],
    ["model: Go.", "onTurnEnd: answer 1", `model: ${CHECK} | More.`, "onTurnEnd: answer 2", `model: ${CHECK}`,
      "onTurnEnd: answer 3"]],
])("answers a message in the same run %s", async (_, input, expected) => {
  const { log, response, session } = await steer(...input)
  expect(log).toEqual(expected)
  expect(response.text).toBe(`answer ${String(expected.filter(line => line.startsWith("model")).length)}`)
  expect(session.hasUnansweredInput()).toBe(false)
})

it.each(["basic", "deep"] as const)("leaves the message for the next run when a hook yields (%s)", async mode => {
  const { log, response, session } = await steer("model", { mode, hooks: { onTurnEnd: () => ({ kind: "yield" }) } })
  expect(log).toEqual(["model: Go.", "onTurnEnd: answer 1"])
  expect(response.text).toBe("answer 1")
  expect(session.hasUnansweredInput()).toBe(true)
})
