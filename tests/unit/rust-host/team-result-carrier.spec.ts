import { expect, it, vi } from "vitest"
import { defineAgent } from "../../../packages/core/src/agent/define/definition.ts"
import { createManagedAgentTeam } from "../../../packages/core/src/agent/team/managed.ts"
import { ModelAdapter } from "../../../packages/core/src/contract/adapter.ts"
import type { GenerateOptions } from "../../../packages/core/src/contract/index.ts"
import type { TeamEngine } from "../../../packages/core/src/internal/rust-host/run-team-sessions.ts"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import { ToolCallId } from "../../../packages/core/src/primitives/index.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"

it("reads retained worker pages inside the shared carrier", async () => {
  const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
    TeamSessionEngine: new () => TeamEngine
  }
  const applies = vi.spyOn(runtime.TeamSessionEngine.prototype, "apply")
  const registry = new ModelRegistry()
  let leadRequests = 0
  let page: unknown
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions, context?: Parameters<ModelAdapter["stream"]>[1]): AsyncGenerator<StreamChunk> {
      if (context?.agentId !== "lead") {
        yield { type: "text-delta", index: 0, text: "Verified evidence." }
      } else if (leadRequests++ === 0) {
        yield {
          type: "tool-call-delta", index: 0, id: ToolCallId("read-result"), name: "get_agent_result",
          argumentsDelta: '{"target":"worker","offset":9,"maxBytes":256}',
        }
        yield { type: "finish", reason: { kind: "tool-calls" } }
        return
      } else {
        for (const message of input.messages) {
          for (const block of message.content) {
            if (block.type !== "tool-result" || block.toolCallId !== "read-result") continue
            const text = block.content[0]
            if (text?.type === "text") page = JSON.parse(text.text)
          }
        }
        yield { type: "text-delta", index: 0, text: "Lead reviewed the evidence." }
      }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", mode: "basic", compaction: false,
    instructions: "Review the evidence.",
  })
  const team = createManagedAgentTeam({ lead, registry, maxWorkers: 2, progressUpdates: false })
  try {
    await team.spawn({ name: "worker", task: "Review the record.", context: "fresh" })
    expect((await team.awaitWorker("worker"))?.text).toBe("Verified evidence.")
    expect((await team.run("Read the result.")).text).toBe("Lead reviewed the evidence.")
    expect(page).toMatchObject({
      name: "worker", role: "peer", status: "idle",
      result: { kind: "completed", status: "completed", text: "evidence." },
      page: { field: "text", offset: 9, nextOffset: null, totalChars: 18 },
    })
    expect(applies.mock.calls.some(([packet]) => /"kind":"tool"/.test(packet as string))).toBe(false)
  } finally {
    try {
      await team.dispose()
    } finally {
      applies.mockRestore()
    }
  }
})
