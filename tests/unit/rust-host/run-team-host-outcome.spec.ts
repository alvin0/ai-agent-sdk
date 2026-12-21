import { expect, it, vi } from "vitest"
import { execute, fixture } from "../helpers/team-batch-fixture.ts"

it("retains an explicit worker outcome and claims it once independently of result paging", async () => {
  const compaction = { compaction: false } as const
  const { adapter, team } = fixture({
    leadSessionOptions: compaction,
    workerSessionOptions: compaction,
    autoLeadCoordination: false,
  })
  try {
    await team.spawn({ name: "worker", task: "Inspect." })
    await vi.waitFor(() => expect(adapter.workers.has("worker")).toBe(true))
    adapter.finishes.get("worker")!.resolve()
    await team.awaitWorker("worker")
    const text = "read 😀漢字"
    const structured = { text, score: 1.5 }
    team.team.recordOutcome("worker", { kind: "failed", text, message: "Partial evidence.", structured })
    const member = team.team.members().find(entry => entry.name === "worker")
    expect(member?.outcome).toEqual({ kind: "failed", text, message: "Partial evidence.", structured })
    const read = () => execute(team, "get_agent_result", { target: "worker", field: "structured" })
    const first = await read()
    const second = await read()
    expect(first.result.structuredTruncated).toBe(false)
    expect(JSON.parse(first.result.structuredPreview)).toEqual(structured)
    expect(second).toEqual(first)
    const textPage = await execute(team, "get_agent_result", { target: "worker", field: "text" })
    expect(textPage.result.structured).toEqual(structured)
    const wait = () => execute(team, "wait_agents", { targets: ["worker"] })
    expect((await wait()).results).toHaveLength(1)
    expect((await wait()).results).toHaveLength(0)
    expect(await team.awaitWorker("worker")).toMatchObject({ text: "evidence/worker/complete" })
  } finally {
    for (const worker of adapter.finishes.values()) worker.resolve()
    await team.dispose()
  }
})
