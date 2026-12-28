import { expect, it, vi } from "vitest"
import { defineAgent } from "../../../packages/core/src/agent/define/definition.ts"
import { createManagedAgentTeam } from "../../../packages/core/src/agent/team/managed.ts"
import { ModelAdapter } from "../../../packages/core/src/contract/adapter.ts"
import type { GenerateOptions } from "../../../packages/core/src/contract/index.ts"
import type { TeamEngine } from "../../../packages/core/src/internal/rust-host/run-team-sessions.ts"
import { deferred } from "../../../packages/core/src/internal/rust-host/executor.ts"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import { ToolCallId } from "../../../packages/core/src/primitives/index.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"

it("settles model-issued spawn and quiet report commands within Rust", async () => {
  const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
    runEngineManagedTeam?: boolean
    TeamSessionEngine: new () => TeamEngine
  }
  const applies = vi.spyOn(binding.TeamSessionEngine.prototype, "apply")
  const finished = vi.spyOn(binding.TeamSessionEngine.prototype, "finishDispose")
  binding.runEngineManagedTeam = true
  const calls = new Map<string, GenerateOptions[]>()
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions, context?: Parameters<ModelAdapter["stream"]>[1]): AsyncGenerator<StreamChunk> {
      const name = context?.agentId ?? "unknown"
      const previous = calls.get(name) ?? []
      calls.set(name, previous)
      previous.push(options)
      if (previous.length === 1) {
        const isLead = name === "lead"
        const argumentsDelta = JSON.stringify(isLead
          ? { name: "worker", task: "Investigate the offline record" }
          : { target: "lead", message: "Found the record" })
        yield {
          type: "tool-call-delta", index: 0, id: ToolCallId(`${name}-call`),
          name: isLead ? "spawn_agent" : "send_input", argumentsDelta,
        }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "text-delta", index: 0, text: `${name} complete` }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Coordinate the verification.", compaction: false,
  })
  const team = createManagedAgentTeam({ lead, registry, maxWorkers: 2 })
  try {
    expect((await team.run("Find the offline record.")).text).toBe("lead complete")
    expect((await team.awaitWorker("worker"))?.text).toBe("worker complete")
    expect(calls.get("worker")).toHaveLength(2)
    const updates = applies.mock.results.map(receipt => JSON.parse(receipt.value as string) as {
      admissions?: { agentId: string }[]
    })
    expect(updates.flatMap(update => update.admissions ?? []).map(member => member.agentId)).toEqual(["worker"])
    expect(applies.mock.calls.some(([packet]) => /"kind":"tool"/.test(packet as string))).toBe(false)
    expect(team.lead.history.snapshot().entries.some(entry => JSON.stringify(entry).includes("Found the record"))).toBe(true)
    await team.team.whenIdle("worker")
    const messages = team.team.messages()
    expect(messages).toHaveLength(3)
    expect(messages[0]).toMatchObject({
      sender: "lead", target: "worker", delivery: "quiet", status: "accepted",
    })
    expect(messages[0]?.content.at(-1)).toMatchObject({ type: "text", text: "Investigate the offline record" })
    const reports = messages.filter(message => message.sender === "worker" && message.target === "lead")
    expect(reports).toHaveLength(2)
    expect(reports[0]).toMatchObject({ delivery: "quiet", status: "accepted" })
    expect(JSON.stringify(reports[0]?.content)).toContain("Found the record")
    expect(reports[1]).toMatchObject({ delivery: "quiet", status: "accepted" })
    expect(JSON.stringify(reports[1]?.content)).toContain("worker complete")
    expect(Object.isFrozen(messages)).toBe(true)
    expect(reports.every(report => Object.isFrozen(report.content))).toBe(true)
    const history = team.lead.history
    const checkpoint = team.lead.snapshot()
    const before = team.snapshot()
    const disposal = team.dispose()
    expect(team.dispose()).toBe(disposal)
    await disposal
    expect(finished).toHaveBeenCalledTimes(1)
    expect(finished.mock.results[0]?.value).toContain("\n")
    const after = team.snapshot()
    // The workers leave a team that closes. Its lead stays in the snapshot as it was.
    expect(after.members).toEqual(before.members.map(member =>
      member.name === "lead" ? member : { ...member, attached: false }))
    expect(after.elapsedMs).toBeGreaterThanOrEqual(before.elapsedMs)
    expect(team.progressUpdates().active).toBe(false)
    // The host can still read what a closed team did. The team handle clears it.
    expect(team.team.messages()).toEqual(messages)
    expect(team.team.members().map(member => member.name)).toEqual(["lead"])
    expect(team.workers()).toEqual([])
    expect(team.lead.history).toBe(history)
    expect(history.snapshot()).toEqual(checkpoint.history)
    expect(team.lead.snapshot()).toEqual(checkpoint)
    expect(reports).toHaveLength(2)
  } finally {
    try {
      await team.dispose()
    } finally {
      finished.mockRestore()
      applies.mockRestore()
      delete binding.runEngineManagedTeam
    }
  }
})

it("parks a wait without a host tool receipt and wakes it in the worker's settlement batch", async () => {
  const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
    runEngineManagedTeam?: boolean
    TeamSessionEngine: new () => TeamEngine
  }
  const prototype = binding.TeamSessionEngine.prototype
  const original = prototype.apply
  const parked = deferred<void>()
  const applies = vi.spyOn(prototype, "apply").mockImplementation(function (this: TeamEngine, packet) {
    const output = original.call(this, packet)
    if (output.includes('"waiting":')) parked.resolve()
    return output
  })
  binding.runEngineManagedTeam = true
  let leadRequests = 0
  let leadHistory = ""
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions, context?: Parameters<ModelAdapter["stream"]>[1]): AsyncGenerator<StreamChunk> {
      if (context?.agentId !== "lead") {
        await parked.promise
        yield { type: "text-delta", index: 0, text: "Worker evidence" }
        yield { type: "finish", reason: { kind: "stop" } }
        return
      }
      const request = leadRequests++
      if (request < 2) {
        const spawn = request === 0
        yield {
          type: "tool-call-delta", index: 0, id: ToolCallId(`lead-${request}`),
          name: spawn ? "spawn_agent" : "wait_agents",
          argumentsDelta: JSON.stringify(spawn
            ? { name: "worker", task: "Inspect the offline record" }
            : { targets: ["worker"] }),
        }
        yield { type: "finish", reason: { kind: "tool-calls" } }
        return
      }
      leadHistory = JSON.stringify(options.messages)
      yield { type: "text-delta", index: 0, text: "Lead done" }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Coordinate the verification.", compaction: false,
  })
  const team = createManagedAgentTeam({ lead, registry, maxWorkers: 2 })
  try {
    expect((await team.run("Find the offline record.")).text).toBe("Lead done")
    expect(leadRequests).toBe(3)
    expect(leadHistory).toContain("Worker evidence")
    expect(applies.mock.calls.some(([packet]) => /"kind":"(?:waitTimer|tool)"/.test(packet as string))).toBe(false)
    expect(applies.mock.results.some(result => result.type === "return" &&
      (JSON.parse(result.value as string).woken as unknown[] | undefined)?.length === 1)).toBe(true)
  } finally {
    parked.resolve()
    try {
      await team.dispose()
    } finally {
      applies.mockRestore()
      delete binding.runEngineManagedTeam
    }
  }
})
