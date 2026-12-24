import {
  ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import {
  defineAgent, defineTool, type AgentRunError, type AgentRunEvent,
} from "../../../packages/core/src/agent/index.ts"

// User code can return or throw any value. The expected results come from the
// TypeScript implementation that the Rust engine replaced.
export type Options = Record<string, unknown>
export type Callback = () => unknown

export const thrown = Object.assign(new Error("offline"), { code: "HOST_OFFLINE" })
export const cyclic = () => {
  const value: Record<string, unknown> = { a: 1 }
  value.self = value
  return value
}
export const interceptor = (hooks: Options) => ({ interceptors: [{ name: "policy", ...hooks }] })

function model(tool: string, args: string, chunk?: Callback) {
  const registry = new ModelRegistry()
  let step = 0
  const attempts = () => step
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      if (step++ > 0) {
        yield { type: "text-delta", index: 0, text: "Done" }
        yield { type: "finish", reason: { kind: "stop" } }
        return
      }
      if (chunk) yield chunk() as StreamChunk
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", id: ToolCallId("call"), name: tool, arguments: args,
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
    }
  }())
  return { registry, attempts }
}

type Call = {
  tool?: Options; call?: string; args?: string; mode?: string; chunk?: Callback; tools?: unknown[]
  signal?: AbortSignal
}

export async function run(options: Options, input: Call = {}) {
  const { tool = {}, call = "check", args = "{}", mode = "basic", chunk, tools = [], signal } = input
  const events: AgentRunEvent[] = []
  const check = { name: "check", description: "Check.", parameters: { type: "object" }, execute: () => "ok", ...tool }
  const { registry, attempts } = model(call, args, chunk)
  const session = defineAgent({
    id: "values", provider: "offline", model: "gpt-6-luna", mode, instructions: "Answer.", compaction: false,
  } as never).createSession({
    registry, tools: [defineTool(check as never), ...tools], ...options,
  } as never)
  try {
    const outcome = await session.run("Go.", {
      onEvent: event => { events.push(event) }, ...(signal ? { signal } : {}),
    }).then(response => ({ kind: response.outcome?.reason.kind, report: response.report }),
      (error: unknown) => ({ error: error as AgentRunError, report: (error as AgentRunError).report }))
    const block = session.history.messages().flatMap(message => message.content)
      .find(item => item.type === "tool-result")
    const text = block?.content.map(item => item.type === "text" ? item.text : item.type).join("")
    const spans = events.filter(event => event.type === "span-end")
    const starts = events.filter(event => event.type === "span-start")
    return { ...outcome, text, events, spans, starts, attempts: attempts() }
  } finally {
    await session.close()
  }
}
