import { expect, it } from "vitest"
import { defineAgent } from "../../../packages/core/src/agent/define/definition.ts"
import { createManagedAgentTeam } from "../../../packages/core/src/agent/team/managed.ts"
import type { TeamTimelineEvent } from "../../../packages/core/src/agent/team/team-timeline.ts"
import { ModelAdapter } from "../../../packages/core/src/contract/adapter.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"

it("publishes ordered observer rows from member admission through settlement", async () => {
  const registry = new ModelRegistry()
  const rows: TeamTimelineEvent[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Fixture content." }
      yield { type: "usage", usage: { inputTokens: 3, outputTokens: 2, totalTokens: 5 } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Coordinate.", compaction: false,
  })
  const team = createManagedAgentTeam({
    registry, lead, autoLeadCoordination: false,
    team: { onEvent(event) { if (event.type === "team-timeline") rows.push(event) } },
  })
  try {
    await team.spawn({ name: "proof", task: "Private test objective.", context: "fresh" })
    await team.awaitWorker("proof")
    const workerRows = rows.filter(row => row.member === "proof")
    expect(workerRows.map(row => row.kind)).toEqual([
      "spawn-requested", "member-started", "spawn-accepted", "model-requested",
      "member-settled", "worker-settled", "slot-released",
    ])
    expect(workerRows.find(row => row.kind === "worker-settled")).toMatchObject({
      status: "completed", usage: { authoritative: true, reported: { totalTokens: 5 } },
    })
    expect(rows.at(-1)).toMatchObject({ kind: "notice-delivered", member: "lead", workers: ["proof"] })
    expect(rows.map(row => row.sequence)).toEqual(rows.map((_, index) => index + 1))
    expect(rows.every(Object.isFrozen)).toBe(true)
    expect(JSON.stringify(rows)).not.toMatch(/Private test objective|Fixture content/)
  } finally {
    await team.dispose()
  }
})
