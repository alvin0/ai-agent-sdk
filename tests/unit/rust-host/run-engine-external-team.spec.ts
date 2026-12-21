import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it("captures the team catalog and notifies the attachment once per owned invocation", async () => {
  const execute = vi.fn(() => "peer report")
  const toolsFor = vi.fn(() => [defineTool({
    name: "peer_report", description: "Read the peer report.", parameters: { type: "object" }, execute,
  })])
  const observeInvocation = vi.fn()
  const attach = vi.fn()
  const instructionsFor = vi.fn((name: string): string => `Coordinate with ${name} for run ${instructionsFor.mock.calls.length}.`)
  const team = { toolsFor, observeInvocation, attach, instructionsFor }
  const registry = new ModelRegistry()
  let calls = 0
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      expect(input.system).toContain("Coordinate with worker for run " + (calls < 2 ? 1 : 2))
      expect(input.tools?.map(tool => tool.name)).toContain("peer_report")
      if (calls++ === 0) {
        expect(observeInvocation).toHaveBeenCalledTimes(1)
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("peer-1"), name: "peer_report", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const session = defineAgent({
    id: "team-port-probe", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the fixture.", compaction: false,
  }).createSession({ registry, team: { team, name: "worker" } })
  try {
    expect(attach).toHaveBeenCalledTimes(1)
    expect(toolsFor).toHaveBeenCalledWith("worker", "full")
    expect(await session.run("Check.")).toMatchObject({ text: "Checked." })
    expect(await session.run("Check again.")).toMatchObject({ text: "Checked." })
    expect(execute).toHaveBeenCalledTimes(1)
    expect(instructionsFor.mock.calls).toEqual([["worker"], ["worker"]])
    expect(observeInvocation.mock.calls).toEqual([
      ["worker", expect.any(AbortSignal)], ["worker", expect.any(AbortSignal)],
    ])
  } finally {
    await session.close()
  }
})
