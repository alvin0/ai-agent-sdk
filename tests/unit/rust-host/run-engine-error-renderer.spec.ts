import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool, ToolError } from "@alvin0/ai-agent-sdk-core/agent"

it.each([false, true])("uses the caller's renderer and falls back when it throws=%s", async throws => {
  const render = vi.fn(({ code }: { code: string }) => {
    if (throws) throw new Error("renderer detail")
    return "Needs review (" + code + ")."
  })
  const expected = throws ? "[LOOKUP_FAILED] Lookup failed." : "Needs review (LOOKUP_FAILED)."
  const registry = new ModelRegistry()
  let rounds = 0
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      if (rounds++ === 0) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("lookup"), name: "lookup", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        expect(request.messages.at(-1)?.content[0]).toMatchObject({
          type: "tool-result", content: [{ type: "text", text: expected }], isError: true,
        })
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const lookup = defineTool({
    name: "lookup", description: "Read the fixture.", parameters: { type: "object" },
    execute() { throw ToolError.respondToModel("Lookup failed.", "LOOKUP_FAILED") },
  })
  const session = defineAgent({
    id: "owned-error-renderer", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the fixture.", tools: [lookup], compaction: false,
  }).createSession({ registry, toolErrorRendering: render })
  try {
    expect(await session.run("Check.")).toMatchObject({ text: "Checked." })
    expect(render).toHaveBeenCalledExactlyOnceWith({ code: "LOOKUP_FAILED", message: "Lookup failed." })
    expect(Object.isFrozen(render.mock.calls[0]?.[0])).toBe(true)
    expect(session.history.entries().find(row => row.event.kind === "tool-result")?.event)
      .toMatchObject({ result: { isError: true, error: { code: "LOOKUP_FAILED", message: "Lookup failed." } } })
  } finally {
    await session.close()
  }
})
