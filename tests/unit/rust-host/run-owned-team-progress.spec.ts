import { expect, it, vi } from "vitest"
import { defineAgent } from "../../../packages/core/src/agent/define/definition.ts"
import { createManagedAgentTeam } from "../../../packages/core/src/agent/team/managed.ts"
import type { TeamProgressEvent } from "../../../packages/core/src/agent/team/team-progress.ts"
import { ModelAdapter } from "../../../packages/core/src/contract/adapter.ts"
import type { GenerateOptions } from "../../../packages/core/src/contract/index.ts"
import type { ToolCallId } from "../../../packages/core/src/primitives/brand.ts"
import { deferred } from "../../../packages/core/src/internal/rust-host/executor.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"

function tool(name: string, argumentsText: string): StreamChunk {
  return { type: "block-end", index: 0, block: {
    type: "tool-call", id: name as ToolCallId, name, arguments: argumentsText,
  } }
}

it("delivers an owned progress batch to user observers and retires its timer on stop", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
  const registry = new ModelRegistry()
  const workerDone = deferred<void>()
  const leadDone = deferred<void>()
  const scheduled = deferred<void>()
  const progress: TeamProgressEvent[] = []
  const requests: GenerateOptions[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      if (request.system?.includes("managed worker 'proof'")) {
        await workerDone.promise
        yield { type: "text-delta", index: 0, text: "Evidence." }
      } else {
        requests.push(request)
        if (requests.length <= 2) {
          yield requests.length === 1
            ? tool("spawn_agent", '{"name":"proof","task":"Check the fixture"}')
            : tool("progress_updates", '{"interval_ms":10,"targets":["proof"]}')
          yield { type: "finish", reason: { kind: "tool-calls" } }
          return
        }
        scheduled.resolve()
        await leadDone.promise
        yield { type: "text-delta", index: 0, text: "Done." }
      }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Coordinate.", compaction: false,
  })
  const team = createManagedAgentTeam({
    registry, lead, autoLeadCoordination: false,
    progressUpdates: { minIntervalMs: 10 },
    team: { onEvent(event) { if (event.type === "team-progress") progress.push(event) } },
  })
  try {
    const run = team.run("Check the fixture.")
    void run.catch(() => undefined)
    await scheduled.promise
    expect(team.progressUpdates()).toMatchObject({ active: true, intervalMs: 10, targets: ["proof"] })
    await vi.advanceTimersByTimeAsync(10)
    expect(progress).toHaveLength(1)
    expect(progress[0]).toMatchObject({
      phase: "report", reportsSent: 1, targets: ["proof"], members: [{ name: "proof" }],
    })
    expect(team.progressUpdates()).toMatchObject({ active: true, reportsSent: 1 })
    team.stopProgressUpdates()
    expect(progress[1]).toMatchObject({ phase: "stopped", reason: "host", reportsSent: 1 })
    await vi.advanceTimersByTimeAsync(100)
    expect(progress).toHaveLength(2)
    expect(team.progressUpdates()).toMatchObject({ active: false, reason: "host" })
    expect(JSON.stringify(requests.flatMap(request => request.messages))).not.toContain("Worker progress:")
    leadDone.resolve()
    workerDone.resolve()
    await run
  } finally {
    leadDone.resolve()
    workerDone.resolve()
    await team.dispose()
    vi.useRealTimers()
  }
})
