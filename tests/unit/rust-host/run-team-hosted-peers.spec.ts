import { expect, it } from "vitest"
import { AgentSdkError } from "../../../packages/core/src/errors/index.ts"
import { defineAgent } from "../../../packages/core/src/agent/index.ts"
import { ModelRegistry } from "../../../packages/core/src/index.ts"
import type { LinkedAgentResult } from "../../../packages/core/src/agent/team/types.ts"
import { fixture, gate } from "../helpers/team-batch-fixture.ts"

const noCompaction = { compaction: false } as const

it("keeps linked transport sends ordered and discards cancelled work before it can start", async () => {
  const { team } = fixture({ leadSessionOptions: noCompaction, workerSessionOptions: noCompaction })
  const entered = gate()
  const release = gate()
  const operation = new AbortController()
  const requests: string[] = []
  const answer: LinkedAgentResult = { kind: "task", succeeded: true, text: "result", contextId: "remote", taskId: "1" }
  team.team.linkAgent({
    name: "remote",
    transport: {
      protocol: "scripted",
      agentId: "external",
      async send(input) {
        expect(input.content[0]).toMatchObject({
          type: "text", text: expect.stringMatching(/^A2A message [a-f0-9-]+ from lead:$/),
        })
        const payload = input.content[1]
        if (payload?.type === "text") requests.push(payload.text)
        if (requests.length === 1) {
          entered.resolve()
          await release.promise
        }
        return answer
      },
    },
  })
  try {
    const first = team.team.followup("lead", "remote", "first")
    await entered.promise
    const second = team.team.followup("lead", "remote", "second", operation.signal)
    const rejected = expect(second).rejects.toThrow("cancel queued send")
    const third = team.team.followup("lead", "remote", "third")
    operation.abort(new Error("cancel queued send"))
    await rejected
    expect(requests).toEqual(["first"])
    release.resolve()
    expect((await first).result).toEqual(answer)
    expect((await third).result).toEqual(answer)
    expect(requests).toEqual(["first", "third"])
    expect(team.team.messages().map(message => message.result)).toEqual([answer, answer])
  } finally {
    release.resolve()
  }
})

it("rejects oversize linked results before publishing a mailbox record", async () => {
  const { team } = fixture({
    leadSessionOptions: noCompaction,
    workerSessionOptions: noCompaction,
    team: { maxLinkedResultBytes: 64 },
  })
  team.team.linkAgent({
    name: "remote",
    transport: {
      protocol: "scripted",
      agentId: "external",
      async send() {
        return { kind: "message", succeeded: true, text: "漢".repeat(60), contextId: "remote" }
      },
    },
  })
  await expect(team.team.followup("lead", "remote", "check")).rejects.toThrow("64-byte limit")
  expect(team.team.messages()).toEqual([])
  expect(team.team.members().find(member => member.name === "remote")).toMatchObject({
    status: "failed",
    outcome: { kind: "failed", message: "linked A2A result exceeds the 64-byte limit" },
  })
})

it("tracks overlapping synchronous wait reservations without releasing another caller's edge", () => {
  const { team } = fixture({ leadSessionOptions: noCompaction, workerSessionOptions: noCompaction })
  team.team.linkAgent({
    name: "remote",
    transport: {
      protocol: "scripted",
      agentId: "external",
      async send() {
        return { kind: "message", succeeded: true, text: "ok", contextId: "remote" }
      },
    },
  })
  const first = team.team.beginWait("lead", ["remote"])
  const second = team.team.beginWait("lead", ["remote"])
  try {
    first()
    first()
    expect(() => team.team.beginWait("remote", ["lead"])).toThrow(AgentSdkError)
  } finally {
    second()
  }
  team.team.beginWait("remote", ["lead"])()
})

it("reads prior attached evidence without exposing it as the outcome of a replacement", async () => {
  const { team } = fixture({ leadSessionOptions: noCompaction, workerSessionOptions: noCompaction })
  const registry = new ModelRegistry()
  const old = defineAgent({ id: "old", provider: "offline", model: "scripted", instructions: "Observe." })
  const replacement = defineAgent({ id: "next", provider: "offline", model: "scripted", instructions: "Observe." })
  team.team.attach(old.createSession({ registry, compaction: false }), { name: "reader" })
  team.team.recordOutcome("reader", { kind: "completed", text: "prior attachment evidence" })
  team.team.detach("reader")
  const tool = team.team.toolsFor("lead", "full").find(candidate => candidate.name === "get_agent_result")!
  const read = () => tool.execute(tool.parse!({ target: "reader", field: "text" }), {
    signal: new AbortController().signal,
  } as Parameters<typeof tool.execute>[1])
  expect(JSON.stringify(await read())).toContain("prior attachment evidence")
  team.team.attach(replacement.createSession({ registry, compaction: false }), { name: "reader" })
  expect(JSON.stringify(await read())).not.toContain("prior attachment evidence")
})

it("routes attached member evidence into the owned lead journal with sender provenance", async () => {
  const { adapter, team } = fixture({ leadSessionOptions: noCompaction, workerSessionOptions: noCompaction })
  adapter.spawn = false
  const reader = defineAgent({
    id: "evidence-reader", provider: "offline", model: "gpt-6-luna", instructions: "Read the offline evidence.",
  }).createSession({ registry: new ModelRegistry(), compaction: false })
  team.team.attach(reader, { name: "reader" })
  try {
    const receipt = await team.team.sendMessage({
      from: "reader", target: "lead", delivery: "quiet", message: "Timestamped evidence.",
    })
    expect(receipt).toMatchObject({ target: "lead", status: "accepted", delivery: "quiet" })
    expect(team.team.messages()).toContainEqual(expect.objectContaining({
      id: receipt.messageId, sender: "reader", senderAgentId: "evidence-reader", target: "lead",
    }))
    expect((await team.run("Summarize the evidence.")).text).toBe("synthesis")
    expect(JSON.stringify(adapter.leads[0]?.messages)).toContain("Timestamped evidence.")
  } finally {
    team.team.detach("reader")
    await reader.close()
  }
})
