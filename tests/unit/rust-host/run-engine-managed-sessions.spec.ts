import { expect, it, vi } from "vitest"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import { attachTeamSession } from "../../../packages/core/src/internal/rust-host/run-engine-session.ts"
import { teamSessionPorts, type TeamEngine } from "../../../packages/core/src/internal/rust-host/run-team-sessions.ts"
import { ModelAdapter } from "../../../packages/core/src/contract/adapter.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import type { GenerateOptions } from "../../../packages/core/src/contract/index.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"
import { defineAgent } from "../../../packages/core/src/agent/define/definition.ts"

const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
  TeamSessionEngine: new () => TeamEngine
}


it("publishes each completed worker to an idle lead and retains all member sessions in Rust", async () => {
  const engine = new binding.TeamSessionEngine()
  const apply = vi.spyOn(engine, "apply")
  const team = teamSessionPorts(engine)
  const calls = new Map<string, GenerateOptions>()
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions, context?: Parameters<ModelAdapter["stream"]>[1]): AsyncGenerator<StreamChunk> {
      calls.set(context?.agentId ?? "", request)
      yield { type: "text-delta", index: 0, text: `Verified ${context?.agentId}.` }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const create = (id: string) => defineAgent({
    id, provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Verify the facts.", compaction: false,
  }).createSession({ registry, conversationId: id + "-conversation" })
  const lead = create("lead")
  attachTeamSession(lead, configuration => team.configure({
    identitySeed: "a".repeat(32), teamId: "team", leadName: "lead", leadAgentId: "lead", maxTaskBytes: 65536,
    maxWorkers: 3, maxQueued: 3, messageByteLimit: 49152, delegationMode: "explicit",
    lead: configuration,
  }))
  const workers = ["first", "second", "third"].map(name => {
    const session = create(name)
    attachTeamSession(session, configuration => team.admitWorker({
      registration: { name, agentId: name, conversationId: session.conversationId, task: "Verify.", context: "fresh" },
      session: configuration,
    }))
    return session
  })
  try {
    const responses = await Promise.all(workers.map(worker => worker.runPending()))
    expect(responses.map(response => response.text)).toEqual(["Verified first.", "Verified second.", "Verified third."])
    expect(JSON.parse(apply.mock.calls[0]![0])).toHaveLength(3)
    for (const name of ["first", "second", "third"]) {
      const request = calls.get(name)
      expect(request?.system).toContain("You are managed worker '" + name + "'.")
      const messages = request?.messages
      expect(messages?.[0]?.source).toMatchObject({ kind: "app", producer: "agent-task-memory" })
      expect(messages?.[1]).toMatchObject({
        role: "user", source: { kind: "agent-message", teamId: "team", sender: "lead", senderAgentId: "lead" },
        content: [expect.objectContaining({ type: "text" }), { type: "text", text: "Verify." }],
      })
    }
    expect(JSON.parse(team.workers()).map(({ name, status }: { name: string; status: string }) => [name, status])).toEqual([
      ["first", "completed"], ["second", "completed"], ["third", "completed"],
    ])
    expect((await lead.run("Summarize.")).text).toBe("Verified lead.")
    const request = calls.get("lead")
    expect(request?.system).toContain("Delegate only when the user or host explicitly asks.")
    const notices = request?.messages.filter(message =>
      message.source.kind === "app" && message.source.producer === "managed-team-settlement") ?? []
    expect(notices).toHaveLength(3)
    const senders = notices.map(message => message.content[0]?.type === "text" && message.content[0].text)
    for (const name of ["first", "second", "third"]) {
      expect(senders.filter(header => header !== false && header?.endsWith(` from ${name}:`))).toHaveLength(1)
    }
    expect(notices.at(-1)?.content).toEqual(expect.arrayContaining([
      expect.objectContaining({ text: expect.stringContaining("All workers settled") }),
    ]))
  } finally {
    await Promise.all([lead.close(), ...workers.map(worker => worker.close())])
    team.free()
  }
})
