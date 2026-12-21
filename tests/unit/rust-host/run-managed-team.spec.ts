import { expect, it, vi } from "vitest"
import { createManagedAgentTeam } from "../../../packages/core/src/agent/team/managed.ts"
import { defineTool } from "../../../packages/core/src/agent/tool/definition.ts"
import { defineAgent } from "../../../packages/core/src/agent/define/definition.ts"
import { ModelAdapter } from "../../../packages/core/src/contract/adapter.ts"
import type { GenerateOptions } from "../../../packages/core/src/contract/index.ts"
import { runEngineAdapter } from "../../../packages/core/src/internal/rust-host/run-engine-registry.ts"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import type { TeamEngine } from "../../../packages/core/src/internal/rust-host/run-team-sessions.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import { deferred } from "../../../packages/core/src/internal/rust-host/executor.ts"
import type { ToolCallId } from "../../../packages/core/src/primitives/brand.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"

it("routes public managed workers and the lead through a single Rust team handle", async () => {
  const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
    runEngineManagedTeam?: boolean
    TeamSessionEngine: new () => TeamEngine
  }
  const originalApply = binding.TeamSessionEngine.prototype.apply
  const apply = vi.spyOn(binding.TeamSessionEngine.prototype, "apply")
  const received: number[][] = []
  apply.mockImplementation(function (this: TeamEngine, ...args: unknown[]) {
    const input = args[0] as string
    expect(JSON.parse(input)).toBeInstanceOf(Array)
    const output = originalApply.call(this, input)
    const rows = JSON.parse(output).members as [number, { settled?: boolean }][]
    const settled = rows.filter(([, result]) => result.settled)
    if (settled.length) {
      received.push(settled.map(([member]) => member))
      expect(settled).toEqual(settled.map(([member]) =>
        [member, { settled: true, step: { effects: [] } }]))
      // Neither partial nor reordered host policies can override a committed batch.
      for (const entries of [settled.slice(1), [...settled].reverse()]) {
        const settle = entries.map(([member]) => ({ member, automatic: false }))
        expect(() => originalApply.call(this, JSON.stringify({ settle }))).toThrow()
      }
    }
    return output
  })
  const member = vi.spyOn(binding.TeamSessionEngine.prototype, "member")
  binding.runEngineManagedTeam = true
  const calls = new Map<string, GenerateOptions>()
  const registry = new ModelRegistry()
  const adapter = new class extends ModelAdapter {
    override async *stream(request: GenerateOptions, context?: Parameters<ModelAdapter["stream"]>[1]): AsyncGenerator<StreamChunk> {
      const agent = context?.agentId ?? "unknown"
      calls.set(agent, request)
      yield { type: "text-delta", index: 0, text: agent + " verified." }
      yield { type: "usage", usage: { inputTokens: 120, outputTokens: 30, totalTokens: 150 } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }()
  registry.registerAdapter(["offline"], adapter)
  expect(runEngineAdapter(registry, "offline")).toBe(adapter)
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Summarize the verification.", compaction: false,
    tools: [defineTool({
      name: "read_fixture", description: "Read the verification fixture.",
      parameters: { type: "object", properties: {} }, execute: () => "fixture",
    })],
  })
  let textReads = 0
  let automaticReads = 0
  const team = createManagedAgentTeam({ registry, lead, maxWorkers: 3, collaboration: false, delegationMode: "explicit",
    get requireWorkerText() { textReads++; return true },
    get autoLeadCoordination() { automaticReads++; return true },
  })
  try {
    const names = ["alpha", "beta", "gamma"]
    const admitted = await Promise.all(names.map(name => team.spawn({ name, task: "Verify.", context: "fresh" })))
    expect(admitted.map(worker => worker.name)).toEqual(names)
    const results = await Promise.all(names.map(name => team.awaitWorker(name)))
    expect(results.map(result => result?.text)).toEqual(names.map(name => name + " verified."))
    expect(results.map(result => result?.succeeded)).toEqual([true, true, true])
    expect(JSON.parse(apply.mock.calls[0]?.[0] as string)).toHaveLength(3)
    expect(received).toEqual([[1, 2, 3]])
    expect([textReads, automaticReads]).toEqual([1, 1])
    expect(member.mock.calls).toEqual([[0]])
    expect((await team.run("Summarize the work.")).text).toBe("lead verified.")
    for (const name of names) {
      const request = calls.get(name)
      expect(request?.system).toContain(`You are managed worker '${name}'.`)
      expect(request?.tools?.map(tool => tool.name)).toEqual(["read_fixture", "send_input"])
    }
    const request = calls.get("lead")
    expect(request?.tools?.map(tool => tool.name)).toEqual([
      "read_fixture", "spawn_agent", "spawn_agents", "close_agent", "send_input", "wait_agents", "get_agent_result", "progress_updates",
    ])
    expect(request?.messages.filter(message => message.source.kind === "app" &&
      message.source.producer === "managed-team-settlement")).toHaveLength(3)
    expect(team.snapshot().members.map(member => [
      member.name, member.runs, member.modelCalls, member.usage?.reported.totalTokens,
    ])).toEqual(["lead", ...names].map(name => [name, 1, 1, 150]))
  } finally {
    try {
      await team.dispose()
      await team.team.dispose()
    } finally {
      apply.mockRestore()
      member.mockRestore()
      delete binding.runEngineManagedTeam
    }
  }
})

it("projects and executes disclosed public controls from the owned member catalog", async () => {
  const registry = new ModelRegistry()
  const modelCatalogs: string[][] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      modelCatalogs.push(options.tools?.map(tool => tool.name) ?? [])
      yield { type: "text-delta", index: 0, text: "Done." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Verify.", compaction: false,
  })
  const team = createManagedAgentTeam({ registry, lead, maxWorkers: 2, progressUpdates: false })
  const signal = new AbortController().signal
  try {
    const catalog = team.lead.effectiveCatalog()
    expect(catalog?.names()).toEqual(["spawn_agent", "spawn_agents"])
    expect(catalog?.has("close_agent")).toBe(false)
    const pinned = catalog?.experimentalForRequest?.(signal)
    await team.run("Verify without a worker.")
    expect(modelCatalogs[0]).toEqual(catalog?.names())
    const spawn = catalog?.get("spawn_agent")
    expect(spawn).toBeDefined()
    const context = { signal } as import("../../../packages/core/src/agent/tool/definition.ts").ToolRunContext
    const request = { task: "Independently verify.", context: "fresh" }
    await expect(spawn?.execute(spawn.parse?.(request), context)).resolves.toMatchObject({ target: "worker_1" })
    await team.awaitWorker("worker_1")
    expect(catalog?.has("close_agent")).toBe(true)
    expect(pinned?.has("close_agent")).toBe(false)
    await team.run("Summarize.")
    expect(modelCatalogs.at(-1)).toEqual(catalog?.names())
    const close = catalog?.get("close_agent")
    expect(close).toBeDefined()
    await expect(close?.execute(close.parse?.({ target: "worker_1" }), context))
      .resolves.toEqual({ target: "worker_1", closed: true })
    expect(team.workers()).toEqual([])
    const read = catalog?.get("get_agent_result")
    expect(read).toBeDefined()
    await expect(read?.execute(read.parse?.({ target: "worker_1" }), context))
      .resolves.toMatchObject({ result: { kind: "completed", text: "Done." } })
  } finally {
    await team.dispose()
  }
})

it("runs an owned push batch across a bounded worker queue and publishes aggregate coverage once", async () => {
  const registry = new ModelRegistry()
  const started = new Map<string, ReturnType<typeof deferred<void>>>()
  const releases = new Map<string, ReturnType<typeof deferred<void>>>()
  for (const name of ["first", "second", "third"]) {
    started.set(name, deferred<void>())
    releases.set(name, deferred<void>())
  }
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      const name = /managed worker '([^']+)'/.exec(request.system ?? "")?.[1]
      if (name !== undefined) {
        started.get(name)?.resolve()
        await releases.get(name)?.promise
      }
      yield { type: "text-delta", index: 0, text: name === "second" ? "" : "Verified." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Verify.", compaction: false,
  })
  const team = createManagedAgentTeam({ registry, lead, maxWorkers: 1, maxQueued: 2, progressUpdates: false })
  try {
    const batch = team.lead.effectiveCatalog()?.get("spawn_agents")
    const context = { signal: new AbortController().signal } as import("../../../packages/core/src/agent/tool/definition.ts").ToolRunContext
    const names = [...started.keys()]
    const request = { tasks: names.map(name => ({ name, task: "Check the record.", item_id: "item-" + name })) }
    await expect(batch?.execute(batch.parse?.(request), context)).resolves.toMatchObject({
      workers: names.map((name, index) => ({ target: name, status: index === 0 ? "running" : "queued" })),
      coverage: { completed: 0, failed: [], pending: names.map(name => "item-" + name), deficit: [] },
    })
    for (const name of names) {
      await started.get(name)?.promise
      releases.get(name)?.resolve()
      await team.awaitWorker(name)
    }
    const reports = team.lead.history.messages().flatMap(message => message.content)
      .filter(block => block.type === "text" && block.text.startsWith("Managed batch settlement: "))
    expect(reports).toEqual([{ type: "text",
      text: 'Managed batch settlement: {"coverage":{"completed":2,"failed":[],"pending":[],"deficit":["item-second"]}}',
    }])
  } finally {
    for (const release of releases.values()) release.resolve()
    await team.dispose()
  }
})

it("releases the next managed effect only after its dependency settles", async () => {
  const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & { runEngineManagedTeam?: boolean }
  binding.runEngineManagedTeam = true
  const release = deferred<void>()
  const started = deferred<void>()
  const order: string[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(
      _options: GenerateOptions, context?: Parameters<ModelAdapter["stream"]>[1],
    ): AsyncGenerator<StreamChunk> {
      const name = context?.agentId ?? "unknown"
      order.push(name)
      if (name === "first") {
        started.resolve()
        await release.promise
      }
      yield { type: "text-delta", index: 0, text: name }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Coordinate the verification.", compaction: false,
  })
  const team = createManagedAgentTeam({ registry, lead, maxWorkers: 3 })
  try {
    await expect(team.spawn({ task: " " })).rejects.toThrow(TypeError)
    await team.spawn({ name: "first", task: "Prepare.", writes: ["src/module"] })
    await started.promise
    await expect(team.spawn({ name: "conflict", task: "Edit.", writes: ["src/module/test.ts"] }))
      .rejects.toThrow("also writes")
    const waiting = await team.spawn({ name: "second", task: "Review.", writes: ["src/module/test.ts"], dependsOn: ["first"] })
    expect(waiting.status).toBe("pending")
    expect(order).toEqual(["first"])
    release.resolve()
    expect((await team.awaitWorker("second"))?.text).toBe("second")
    expect(order).toEqual(["first", "second"])
  } finally {
    release.resolve()
    try {
      await team.dispose()
    } finally {
      delete binding.runEngineManagedTeam
    }
  }
})


it("joins the lead with one synthesis wake when a worker settles during agent-end", async () => {
  const registry = new ModelRegistry()
  const ready = deferred<void>()
  const finish = deferred<void>()
  let leadRequests = 0
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      if (request.system?.includes("managed worker 'proof'")) {
        ready.resolve()
        await finish.promise
        yield { type: "text-delta", index: 0, text: "Worker evidence." }
      } else {
        leadRequests += 1
        if (leadRequests === 1) {
          yield { type: "block-end", index: 0, block: {
            type: "tool-call", name: "spawn_agent",
            id: "verification" as ToolCallId,
            arguments: '{"name":"proof","task":"Check the result"}',
          } }
          yield { type: "finish", reason: { kind: "tool-calls" } }
          return
        }
        const evidence = JSON.stringify(request.messages).includes("Worker evidence.")
        yield { type: "text-delta", index: 0, text: evidence ? "Verified with evidence." : "Waiting." }
      }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Coordinate.", compaction: false,
  })
  const team = createManagedAgentTeam({ registry, lead, progressUpdates: false })
  const wakes = vi.spyOn(team.lead, "runPending")
  try {
    let sawYield = false
    const result = await team.run("Verify the result.", { onEvent: async event => {
      if (event.type !== "agent-end" || sawYield) return
      expect(event.outcome.yielded).toBe(true)
      sawYield = true
      await ready.promise
      finish.resolve()
      await team.awaitWorker("proof")
    } })
    expect(sawYield).toBe(true)
    expect(wakes).toHaveBeenCalledTimes(1)
    expect(leadRequests).toBe(3)
    expect(result.text).toBe("Verified with evidence.")
  } finally {
    finish.resolve()
    await team.dispose()
  }
})

it("cancels invocation-owned queue entries before releasing the active model capability", async () => {
  const registry = new ModelRegistry()
  const started = deferred<void>()
  const seen: string[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      const worker = /managed worker '([^']+)'/.exec(request.system ?? "")?.[1]
      if (worker !== undefined) {
        seen.push(worker)
        if (worker === "first") {
          started.resolve()
          if (request.signal !== undefined) {
            await new Promise<void>(resolve => {
              if (request.signal?.aborted) resolve()
              else request.signal?.addEventListener("abort", () => resolve(), { once: true })
            })
          }
        }
        yield { type: "text-delta", index: 0, text: "Worker evidence." }
        yield { type: "finish", reason: { kind: "stop" } }
        return
      }
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", name: "spawn_agents",
        id: "queued-batch" as ToolCallId,
        arguments: '{"join":true,"tasks":[{"name":"first","task":"Check first"},{"name":"second","task":"Check second"}]}',
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
    }
  }())
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Coordinate.", compaction: false,
  })
  const team = createManagedAgentTeam({ registry, lead, progressUpdates: false, maxWorkers: 1, maxQueued: 1 })
  const controller = new AbortController()
  const pending = team.run("Check both inputs.", { signal: controller.signal })
  void pending.catch(() => undefined)
  try {
    await started.promise
    const failure = new Error("stop this invocation")
    controller.abort(failure)
    await expect(pending).rejects.toMatchObject({ cause: failure })
    expect(team.workers()).toHaveLength(0)
    expect(seen).toEqual(["first"])
    await team.spawn({ name: "replacement", task: "Check replacement." })
    await team.awaitWorker("replacement")
    expect(seen).toEqual(["first", "replacement"])
  } finally {
    controller.abort()
    await team.dispose()
  }
})

it.each(["host-first", "model-first"] as const)(
  "keeps owned follow-up activations and their receipts separate (%s)", async order => {
    const registry = new ModelRegistry()
    const starts = Array.from({ length: 3 }, () => deferred<GenerateOptions>())
    const replies = Array.from({ length: 3 }, () => deferred<string>())
    let round = 0
    registry.registerAdapter(["offline"], new class extends ModelAdapter {
      override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
        const start = starts[round]
        const reply = replies[round]
        round++
        if (start === undefined || reply === undefined) throw new Error("Unexpected extra worker activation")
        start.resolve(request)
        const text = await reply.promise
        yield { type: "text-delta", index: 0, text }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }())
    const lead = defineAgent({
      id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Verify.", compaction: false,
    })
    const team = createManagedAgentTeam({ registry, lead, maxWorkers: 1, autoLeadCoordination: false,
      progressUpdates: false })
    const context = { signal: new AbortController().signal } as
      import("../../../packages/core/src/agent/tool/definition.ts").ToolRunContext
    const execute = (name: string, args: unknown) => {
      const tool = team.lead.effectiveCatalog()?.get(name)
      if (tool === undefined) throw new Error("Missing owned tool " + name)
      return tool.execute(tool.parse?.(args), context)
    }
    const host = () => team.team.followup("lead", "worker", "Bounded host input")
    const model = () => execute("send_input", { target: "worker", message: "Bounded model input" })
    try {
      await team.spawn({ name: "worker", task: "Initial objective" })
      await starts[0]!.promise
      replies[0]!.resolve("Initial result")
      await team.awaitWorker("worker")
      await execute("wait_agents", { targets: ["worker"] })
      const firstHost = order === "host-first"
      await (firstHost ? host() : model())
      const first = await starts[1]!.promise
      await (firstHost ? model() : host())
      const waiting = Promise.resolve(execute("wait_agents", { targets: ["worker"] }))
      const firstResult = firstHost ? "Host evidence" : "Model evidence"
      const secondResult = firstHost ? "Model evidence" : "Host evidence"
      replies[1]!.resolve(firstResult)
      const second = await starts[2]!.promise
      const message = JSON.stringify(first.messages)
      expect(message).toContain(firstHost ? "Bounded host input" : "Bounded model input")
      expect(message).not.toContain(firstHost ? "Bounded model input" : "Bounded host input")
      expect(JSON.stringify(second.messages)).toContain(firstHost ? "Bounded model input" : "Bounded host input")
      replies[2]!.resolve(secondResult)
      await expect(waiting).resolves.toEqual({
        results: [firstResult, secondResult].map(result => ({ target: "worker", status: "completed", result })),
        timed_out: false,
      })
      expect(round).toBe(3)
      await expect(execute("wait_agents", { targets: ["worker"] })).resolves.toEqual({ results: [], timed_out: false })
    } finally {
      for (const reply of replies) reply.resolve("cleanup")
      await team.dispose()
    }
  },
)

it("rejects an inherited worker tool when its lead policy is missing", () => {
  const registry = new ModelRegistry()
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Verify.", compaction: false,
    tools: [defineTool({
      name: "inspect_fixture", description: "Inspect a verification fixture.",
      parameters: { type: "object" }, execute: () => "fixture",
    })],
  })
  const approvals = { request: async () => "deny" as const }
  expect(() => createManagedAgentTeam({ registry, lead, leadSessionOptions: { approvals } }))
    .toThrow("requires the lead's same approvals")
})
