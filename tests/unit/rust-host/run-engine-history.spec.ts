import { afterEach, expect, it } from "vitest"
import { createUserMessage, ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
  AgentSessionEngine: new (config: string) => object
}
const Engine = binding.AgentSessionEngine

afterEach(() => {
  binding.AgentSessionEngine = Engine
})

it("retains a live history object and appends external writes through the Rust journal", async () => {
  let starts = 0
  binding.AgentSessionEngine = new Proxy(Engine, {
    construct(target, args, derived) {
      starts++
      return Reflect.construct(target, args, derived)
    },
  })
  const rows: unknown[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      rows.push(options.messages.map(message => message.content))
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "live-history", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the facts.", compaction: false,
  }).createSession({ registry })
  try {
    const history = session.history
    await session.run("First check.")
    expect(session.history).toBe(history)
    expect(history.entries()).toHaveLength(2)
    const before = history.snapshot()
    const [first] = history.entries()
    const message = createUserMessage({
      content: [{ type: "text", text: "Application context." }], source: { kind: "app", producer: "test" },
    })
    const row = history.append({ kind: "user", message })
    expect(history.entries()[2]).toBe(row)
    expect(history.messages()[2]).toBe(row.event.kind === "user" && row.event.message)
    expect(history.generation()).toBe(0)
    expect(before.entries).toHaveLength(2)
    await session.run("Second check.")
    expect(starts).toBe(1)
    expect(history.entries()[0]).toBe(first)
    expect(history.entries()).toHaveLength(5)
    expect(rows[1]).toContainEqual(message.content)
  } finally {
    await session.close()
  }
})
