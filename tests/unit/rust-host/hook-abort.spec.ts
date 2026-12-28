import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { defineAgent, defineTool } from "../../../packages/core/src/agent/index.ts"

// A run that is aborted inside a hook of the turn, and what the next run of the session reads. The rules
// come from the TypeScript implementation, and this file passes on its sources too.
const MARKER = "The previous request was interrupted"

class Model extends ModelAdapter {
  read: string[] = []
  fails = false
  calls = false

  override async *stream({ messages }: GenerateOptions): AsyncGenerator<StreamChunk> {
    this.read = messages.flatMap(message => typeof message.content === "string" ? [message.content]
      : message.content.map(block => block.type === "text" ? block.text : block.type))
      .filter(text => !text.startsWith("<task-memory>"))
    if (this.fails) throw new Error("model down")
    if (this.calls && !this.read.includes("tool-result")) {
      yield { type: "block-end", index: 0, block: { type: "tool-call", id: ToolCallId("one"), name: "check", arguments: "{}" } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
      return
    }
    yield { type: "text-delta", index: 0, text: "Done." }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

const cases = [
  ["beforeStep", {}, ["Go.", "Next."]],
  ["onTurnEnd", {}, ["Go.", "Done.", "Next."]],
  ["beforeCompletion", {}, ["Go.", "Done.", "Next."]],
  ["afterToolBatch", { calls: true }, ["Go.", "tool-call", "tool-result", "Next."]],
  ["onRequestError", { fails: true }, ["Go.", MARKER, "Next."]],
] as const

async function abortIn(hook: string, setting: object, ends: "with the abort" | "by itself") {
  const registry = new ModelRegistry()
  const model = Object.assign(new Model(), setting)
  registry.registerAdapter(["offline"], model)
  const check = defineTool({ name: "check", description: "Check.", parameters: { type: "object" }, execute: () => "ok" })
  const controller = new AbortController()
  let active = true
  const hooks = { [hook]: (context: { signal: AbortSignal }) => {
    if (!active) return undefined
    controller.abort(new Error("stop now"))
    if (ends === "by itself") return undefined
    return new Promise((_, reject) => {
      if (context.signal.aborted) reject(context.signal.reason as Error)
      context.signal.addEventListener("abort", () => { reject(context.signal.reason as Error) })
    })
  } }
  const session = defineAgent({ id: "agent", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Answer.", compaction: false, tools: [check] }).createSession({ registry, hooks } as never)
  const error = await session.run("Go.", { signal: controller.signal }).then(() => undefined, (cause: unknown) => cause)
  active = false
  Object.assign(model, { fails: false, calls: false })
  const running = session.isRunning
  const next = await session.run("Next.")
  return { error, running, next: next.text, read: model.read.map(text => text.startsWith(MARKER) ? MARKER : text) }
}

it.each(cases)("ends a run that is aborted in %s, and keeps its history", async (hook, setting, read) => {
  for (const ends of ["with the abort", "by itself"] as const) {
    const result = await abortIn(hook, setting, ends)
    expect(result.error).toMatchObject({ name: "AgentRunError", code: "AGENT_RUN_FAILED" })
    expect(result.error).toMatchObject({ report: { status: "aborted" } })
    expect([result.running, result.next]).toEqual([false, "Done."])
    expect(result.read).toEqual(read)
  }
})
