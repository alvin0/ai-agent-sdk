import { afterEach, expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
  AgentSessionEngine: new (input: string) => object
}
const Engine = binding.AgentSessionEngine

afterEach(() => {
  binding.AgentSessionEngine = Engine
})

it("reviews a replacement and publishes a denied sibling in model order", async () => {
  let started = 0
  binding.AgentSessionEngine = new Proxy(Engine, {
    construct(target, args, receiver) {
      started++
      return Reflect.construct(target, args, receiver)
    },
  })
  const registry = new ModelRegistry()
  const effects: string[] = []
  let calls = 0
  const validated = (args: unknown) => (args as { number: number }).number
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      if (++calls === 1) {
        for (let number = 1; number <= 2; number++) {
          yield { type: "block-end", index: number, block: {
            type: "tool-call", id: ToolCallId(`tool-${number}`), name: "check", arguments: JSON.stringify({ number }),
          } }
        }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const tool = defineTool({
    name: "check", description: "Check the item.", parameters: { type: "object" },
    parse(value) {
      const number = validated(value)
      effects.push(`parse:${number}`)
      return { number }
    },
    execute(args) { effects.push(`execute:${validated(args)}`); return "Checked" },
  })
  const session = defineAgent({
    id: "tool-policy", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the facts.", tools: [tool], compaction: false,
  }).createSession({
    registry,
    interceptors: [{
      name: "guard", rewritesArguments: () => true,
      async before(call, next) {
        const number = validated(call.args)
        effects.push(`guard:${number}`)
        if (number === 2) return { kind: "deny", reason: "item two denied" }
        if (number === 1) return { kind: "ask", reason: "check the permission policy" }
        expect(call.replaceArgs).toBeUndefined()
        return next()
      },
      async permission(call) {
        effects.push(`permission:${validated(call.args)}`)
        return { decision: "allow", updatedArgs: { number: 3 } }
      },
      async denied(call, reason, by) {
        effects.push(`denied:${validated(call.args)}:${reason}:${by}`)
      },
    }],
  })
  try {
    expect((await session.run("Check both items.")).text).toBe("Checked.")
    expect(started).toBe(1)
    expect(effects).toEqual([
      "parse:1", "guard:1", "permission:1", "parse:3", "guard:3", "execute:3",
      "parse:2", "guard:2", "denied:2:item two denied:interceptor",
    ])
    const receipts = session.history.entries().flatMap(({ event }) => event.kind === "tool-result" ? [event] : [])
    expect(receipts).toMatchObject([
      { callId: "tool-1", result: { isError: false } },
      { callId: "tool-2", result: { isError: true, error: { code: "TOOL_DENIED", message: "item two denied" } } },
    ])
  } finally {
    await session.close()
  }
})
