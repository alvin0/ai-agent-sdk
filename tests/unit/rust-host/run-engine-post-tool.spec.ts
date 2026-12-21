import { postTool } from "./run-engine-reference.ts"
import { afterEach, expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

const runtime = requireRustRuntime()
const carrier = runtime as typeof runtime & { AgentSessionEngine: new (config: string) => object }
const SessionEngine = carrier.AgentSessionEngine
afterEach(() => {
  carrier.AgentSessionEngine = SessionEngine
})

it("executes sibling bodies concurrently and reviews their results in model order", async () => {
  async function run() {
    let starts = 0
    carrier.AgentSessionEngine = new Proxy(SessionEngine, {
      construct(target, args, derived) {
        starts++
        return Reflect.construct(target, args, derived)
      },
    })
    const order: string[] = []
    const receipts: unknown[] = []
    let round = 0
    const registry = new ModelRegistry()
    registry.registerAdapter(["offline"], new class extends ModelAdapter {
      override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
        if (round++ === 0) {
          for (const [index, name] of ["first", "second"].entries()) yield {
            type: "block-end", index, block: { type: "tool-call", id: ToolCallId(name), name, arguments: "{}" },
          }
          yield { type: "finish", reason: { kind: "tool-calls" } }
          return
        }
        for (const message of options.messages) {
          for (const block of message.content) {
            if (block.type === "tool-result") receipts.push([block.toolCallId, block.isError, block.content])
          }
        }
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }())
    let release!: () => void
    const wait = new Promise<void>(resolve => { release = resolve })
    const first = defineTool({
      name: "first", description: "Wait for the other callback.", parameters: { type: "object" },
      isConcurrencySafe: () => true,
      async execute() { order.push("first-start"); await wait; return "first value" },
    })
    const second = defineTool({
      name: "second", description: "Release the waiting callback.", parameters: { type: "object" },
      isConcurrencySafe: () => true,
      execute() { order.push("second-start"); release(); return "second value" },
    })
    const session = defineAgent({
      id: "tool-review", provider: "offline", model: "gpt-6-luna", mode: "basic", compaction: false,
      instructions: "Check both readings.", tools: [first, second],
    }).createSession({
      registry,
      interceptors: [
        { name: "outer", async after(call, result, next) {
          order.push(`outer:${call.toolName}:${result.isError}`)
          const pending = next()
          order.push(`next-returned:${call.toolName}`)
          const decision = await pending
          order.push(`decision:${decision.kind}`)
          return decision
        } },
        { name: "inner", async after(call, _result, next) {
          order.push(`inner:${call.toolName}`)
          if (call.toolName !== "first") return await next()
          return { kind: "replace", content: [{ type: "text", text: "Reviewed first." }] }
        } },
      ],
    })
    try {
      const result = await session.run("Read both inputs.")
      expect(starts).toBe(1)
      expect(result.text).toBe("Checked.")
      return { order, receipts }
    } finally {
      await session.close()
    }
  }

  const result = await run()
  expect(result.order).toEqual(["first-start", "second-start", "outer:first:false", "inner:first", "next-returned:first", "decision:replace",
    "outer:second:false", "inner:second", "next-returned:second", "decision:accept"])
  expect(result).toEqual(postTool)
})
