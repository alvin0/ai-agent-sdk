import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

it("runs a clarification broker and retains the self-check across the next model round", async () => {
  const answer = { answers: { source: { answers: ["A"] } } }
  const request = vi.fn(async () => answer)
  const registry = new ModelRegistry()
  let calls = 0
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      expect(input.tools?.map(tool => tool.name)).toEqual(["submit_result", "request_user_input"])
      const round = calls++
      if (round < 2) {
        if (round === 1) expect(input.messages.at(-1)?.content[0]).toMatchObject({
          type: "tool-result", content: [{ type: "text", text: JSON.stringify(answer, null, 2) }],
        })
        const name = round === 0 ? "request_user_input" : "submit_result"
        const args = round === 0 ? {
          questions: [{ id: "source", header: "Source", question: "Which source?", options: [
            { label: "A", description: "First source." }, { label: "B", description: "Second source." },
          ] }],
        } : { summary: "Checked the source.", evidence: ["A"] }
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("clarification-" + round), name, arguments: JSON.stringify(args),
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const session = defineAgent({
    id: "owned-clarification", provider: "offline", model: "gpt-6-luna", mode: "deep-human-in-loop",
    instructions: "Check the fixture.", compaction: false,
  }).createSession({ registry, userInput: { request } })
  try {
    const run = session.stream("Check.")
    const types: string[] = []
    for await (const event of run) types.push(event.type)
    expect(types.indexOf("user-input-request")).toBeGreaterThan(-1)
    expect(types.indexOf("user-input-response")).toBeGreaterThan(types.indexOf("user-input-request"))
    expect(types.indexOf("tool-result")).toBeGreaterThan(types.indexOf("user-input-response"))
    expect(await run.result).toMatchObject({ outcome: { completed: true, text: "Checked." } })
    expect(request).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ requestId: "clarification-0", isBlocking: true }), expect.any(AbortSignal),
    )
  } finally {
    await session.close()
  }
})
