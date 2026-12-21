import { expect, it, vi } from "vitest"
import { defineAgent } from "../../../packages/core/src/agent/define/definition.ts"
import { createManagedAgentTeam } from "../../../packages/core/src/agent/team/managed.ts"
import { ModelAdapter, type GenerateOptions } from "../../../packages/core/src/contract/index.ts"
import type { TeamEngine } from "../../../packages/core/src/internal/rust-host/run-team-sessions.ts"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"

it("publishes one quiet receipt after retaining its mailbox and history records", async () => {
  const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
    TeamSessionEngine: new () => TeamEngine
  }
  const send = vi.spyOn(runtime.TeamSessionEngine.prototype, "sendLocalMessage")
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(request)
      yield { type: "text-delta", index: 0, text: "Done." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Coordinate.", compaction: false,
  })
  const team = createManagedAgentTeam({ registry, lead, progressUpdates: false })
  try {
    await team.spawn({ name: "proof", task: "Check the fixture." })
    await team.awaitWorker("proof")
    const alreadyRequested = requests.length
    const receipt = await team.team.sendMessage({ from: "proof", target: "lead", message: "Independent evidence." })
    expect(receipt).toMatchObject({ status: "accepted", delivery: "quiet", target: "lead" })
    expect(send).toHaveBeenCalledTimes(1)
    expect(requests).toHaveLength(alreadyRequested)
    expect(team.team.messages().at(-1)).toMatchObject({
      id: receipt.messageId, status: "accepted", sender: "proof", target: "lead",
    })
    await team.run("Summarize the results.")
    expect(JSON.stringify(requests[alreadyRequested]?.messages)).toContain("Independent evidence.")
  } finally {
    send.mockRestore()
    await team.dispose()
  }
})

it("wakes an idle worker without a second delivery call or replaying its initial task", async () => {
  const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
    TeamSessionEngine: new () => TeamEngine
  }
  const send = vi.spyOn(runtime.TeamSessionEngine.prototype, "sendLocalMessage")
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(request)
      yield { type: "text-delta", index: 0, text: `Reply ${requests.length}.` }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Coordinate.", compaction: false,
  })
  const team = createManagedAgentTeam({ registry, lead, progressUpdates: false })
  try {
    const worker = await team.spawn({ name: "proof", task: "Check the fixture." })
    await expect(team.awaitWorker("proof")).resolves.toMatchObject({ text: "Reply 1." })
    await expect(team.team.followup("lead", "proof", "Check the updated fixture.")).resolves.toMatchObject({
      status: "accepted", delivery: "wakeup", target: "proof",
    })
    await expect(team.awaitWorker("proof")).resolves.toMatchObject({
      text: "Reply 2.", conversationId: worker.conversationId,
    })
    expect(send).toHaveBeenCalledTimes(1)
    expect(requests).toHaveLength(2)
    const taskTexts = requests[1]?.messages
      .filter(message => message.source.kind === "agent-message")
      .flatMap(message => message.content.flatMap(block => block.type === "text" ? [block.text] : []))
    expect(taskTexts?.filter(text => text === "Check the fixture.")).toHaveLength(1)
    expect(taskTexts?.filter(text => text === "Check the updated fixture.")).toHaveLength(1)
  } finally {
    send.mockRestore()
    await team.dispose()
  }
})


it("uses owned compatibility controls with a finite lead step budget", async () => {
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(request)
      yield { type: "text-delta", index: 0, text: "Done." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Coordinate.", maxTurns: 5, compaction: false,
  })
  const team = createManagedAgentTeam({ registry, lead, modelToolSurface: "legacy", progressUpdates: false })
  try {
    await team.spawn({ name: "proof", task: "Check the fixture." })
    await team.awaitWorker("proof")
    const tools = team.team.toolsFor("lead")
    expect(tools.map(tool => tool.name)).toEqual([
      "list_agents", "get_agent_result", "send_message", "followup_task", "wait_agents",
    ])
    const roster = tools.find(tool => tool.name === "list_agents")!
    const result = await roster.execute!(roster.parse!({}), { signal: new AbortController().signal } as never)
    expect(result).toMatchObject([
      { name: "lead", status: "idle", role: "lead" }, { name: "proof", status: "idle", role: "peer" },
    ])
    expect(JSON.stringify(result)).not.toContain('"outcome"')
    const close = team.lead.effectiveCatalog()!.get("close_agent")!
    await expect(close.execute!(close.parse!({ name: "proof" }), { signal: new AbortController().signal } as never))
      .resolves.toEqual({ worker: "proof", closed: true, previousStatus: "completed" })
    await team.run("Finish.")
    expect(requests.at(-1)?.tools?.map(tool => tool.name)).toEqual([
      "spawn_agent", "spawn_agents", "close_agent", ...tools.map(tool => tool.name),
    ])
  } finally {
    await team.dispose()
  }
})
