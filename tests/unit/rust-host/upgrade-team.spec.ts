import { expect, it } from "vitest"
import { createAgentRuntime, ModelAdapter, ModelRegistry, ToolCallId,
  type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, defineAgent, type ManagedAgentTeamOptions } from "@alvin0/ai-agent-sdk-core/agent"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"

class Script extends ModelAdapter {
  readonly requests: GenerateOptions[] = []
  readonly calls: [string, object][] = []
  readonly order: string[] = []
  delay = 0
  workerDelay = 0

  override async resolveModel(provider: string, id: string) {
    return { provider, id, name: id, context: { contextWindow: 32000 } }
  }

  override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
    this.requests.push(request)
    this.order.push("request")
    if (this.delay) await new Promise(resolve => setTimeout(resolve, this.delay))
    const worker = request.system?.includes("managed worker 'worker'")
    if (worker && this.workerDelay) await new Promise(resolve => setTimeout(resolve, this.workerDelay))
    const call = worker ? undefined : this.calls.shift()
    if (call) {
      yield { type: "block-end", index: 0, block: { type: "tool-call", id: ToolCallId("c" + this.requests.length),
        name: call[0], arguments: JSON.stringify(call[1]) } }
    } else {
      yield { type: "block-end", index: 0, block: { type: "text", text: "ok" } }
    }
    yield { type: "finish", reason: { kind: call ? "tool-calls" : "stop" } }
  }
}

function setup(options: Partial<ManagedAgentTeamOptions> = {}) {
  const registry = new ModelRegistry()
  const model = new Script()
  registry.registerAdapter(["fixture"], model)
  const lead = defineAgent({ id: "lead", provider: "fixture", model: "test", instructions: "Lead.", maxTurns: 8 })
  const team = createManagedAgentTeam({ registry, lead, leadName: "lead", modelToolSurface: "legacy",
    lifecycleHooks: { SubagentStart: [{ handler() { model.order.push("start") } }] }, ...options })
  return { model, team }
}

const request = { name: "worker", task: "Read." }

it("admits immediate quiet input before the first worker request and preserves completion", async () => {
  const { team, model } = setup()
  try {
    team.team.subscribe(event => {
      if (event.type === "team-timeline") model.order.push(event.kind)
    })
    await team.spawn(request)
    expect(model.order).toContain("spawn-accepted")
    expect(model.order).not.toContain("start")
    await team.team.sendMessage({ from: "lead", target: "worker", message: "also this", delivery: "quiet" })
    expect(await team.awaitWorker("worker")).toMatchObject({ succeeded: true, text: "ok" })
    expect(team.workers()[0]?.result?.succeeded).toBe(true)
    expect(model.requests).toHaveLength(1)
    expect(JSON.stringify(model.requests[0]?.messages)).toContain("also this")
    expect(model.order.indexOf("start")).toBeLessThan(model.order.indexOf("request"))
  } finally { await team.dispose() }
})

it("allows the host to observe an idle followup before the next settlement message", async () => {
  const { team } = setup()
  try {
    await team.spawn(request)
    await team.awaitWorker("worker")
    const count = team.team.messages().length
    await team.team.followup("lead", "worker", "more")
    await team.team.whenIdle("worker")
    expect(team.team.messages()).toHaveLength(count + 1)
    await new Promise(resolve => setTimeout(resolve, 10))
    expect(team.team.messages()).toHaveLength(count + 2)
  } finally { await team.dispose() }
})

it.each([
  [{}, { ...request, task: null }, "worker task must be a non-empty string"],
  [{}, { ...request, dependsOn: 3 }, /map is not a function|must be an array/],
  [{}, { ...request, writes: 3 }, /map is not a function|must be an array/],
  [{}, { ...request, role: null }, "worker role must be a non-empty string"],
  [{}, { ...request, writes: [2] }, "worker write scope must be a non-empty string"],
  [{}, { ...request, name: " " }, "managed agent name must be a non-empty string"],
  [{}, { ...request, dependsOn: [""] }, "managed agent name must be a non-empty string"],
  [{}, { ...request, specialty: 3 }, "worker specialty must be a non-empty string"],
  [{ team: { maxMailboxBytes: 1 } }, request, "A2A team reached its 1-byte mailbox limit"],
  [{ maxTaskBytes: 1 }, request, "worker task exceeds the 1-byte limit"],
  [{ maxSpecialtyBytes: 1 }, { ...request, specialty: "é" }, "worker specialty exceeds the 1-byte limit"],
  [{}, { ...request, name: "1" },
    "managed agent name must start with a letter and contain only letters, digits, _ or -"],
  [{}, { ...request, context: "bad" }, "worker context must be 'fresh' or 'fork'"],
] as const)("reports the original spawn validation error %s %s", async (options, input, message) => {
  const { team } = setup(options)
  try {
    await expect(team.spawn(input as typeof request)).rejects.toThrow(message)
  } finally { await team.dispose() }
})

it("runs the accepted peer wake before the next lead request", async () => {
  const model = new Script()
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["fixture"], setup(host) { host.registerAdapter(model) } })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  const team = runtime.team({ id: "group", members: (["lead", "peer"] as const).map(name => ({
    name, role: name, agent: runtime.agent({ id: name, instructions: "Answer.",
      model: { provider: "fixture", id: "test" } }),
  })) })
  try {
    await team.sendMessage({ from: "lead", target: "peer", message: "peer task", delivery: "wakeup" })
    await team.run("lead", "lead task")
    expect(model.requests[0]?.messages[0]?.source?.kind).toBe("agent-message")
  } finally {
    await team.close()
    await runtime.close()
  }
})

it("traces the effective tools, formats board results and leaves the work budget intact", async () => {
  const hooks: unknown[] = []
  const { team, model } = setup({ collaboration: true, lifecycleHooks: {
    TaskCreated: [{ handler(input) { hooks.push(input) } }],
    TaskCompleted: [{ handler(input) { hooks.push(input) } }],
  } })
  model.calls.push(["task_create", { id: "t", title: "Test" }],
    ["task_update", { id: "t", action: "claim", expectedRevision: 1 }],
    ["task_update", { id: "t", action: "complete", expectedRevision: 2, result: "ok" }], ["task_list", {}])
  const spans: unknown[] = []
  const texts: string[] = []
  try {
    const response = await team.run("work", { onEvent(event) {
      if (event.type === "span-start" && event.kind === "chat") spans.push(event.input)
      if (event.type === "tool-result") {
        for (const block of event.result.content) if (block.type === "text") texts.push(block.text)
      }
    } })
    expect(response.outcome.toolCalls).toBe(0)
    expect(texts).toHaveLength(4)
    expect(texts.every(text => text.includes('\n  '))).toBe(true)
    expect(spans).toHaveLength(5)
    spans.forEach((span, i) => expect(span).toMatchObject({ tools: model.requests[i]?.tools?.map(t => t.name) }))
    expect(hooks).toMatchObject([1, 3].map(step => ({ runId: expect.any(String), turn: 1, step })))
  } finally { await team.dispose() }
})

it("ends the run when a task hook requests a stop", async () => {
  const { team, model } = setup({ collaboration: true, lifecycleHooks: {
    TaskCreated: [{ handler: () => ({ continue: false, stopReason: "stop now" }) }],
  } })
  model.calls.push(["task_create", { id: "t", title: "Test" }])
  try {
    await expect(team.run("work")).rejects.toMatchObject({ code: "LIFECYCLE_HOOK_STOP", message: "stop now" })
    expect(model.requests).toHaveLength(1)
  } finally { await team.dispose() }
})

it.each([true, false])("preserves wait results and validation codes for valid targets %s", async valid => {
  const { team, model } = setup({ modelToolSurface: "lean", lifecycleHooks: {
    SubagentStart: [{ handler() {} }], SubagentStop: [{ handler() {} }],
  } })
  model.calls.push(["spawn_agent", request], ["wait_agents", { targets: valid ? ["worker"] : [] }])
  const texts: string[] = []
  try {
    const response = await team.run("work", { onEvent(event) {
      if (event.type === "tool-result") {
        for (const block of event.result.content) if (block.type === "text") texts.push(block.text)
      }
    } })
    expect(response.outcome.toolCalls).toBe(1)
    expect(texts[0]).toMatch(/^\{"target":"worker","status":"running"/)
    if (valid) {
      expect(JSON.parse(texts[1]!)).toEqual({
        results: [{ target: "worker", status: "completed", result: "ok" }], timed_out: false,
      })
    } else {
      expect(texts[1]).toBe("[INVALID_ARGUMENTS] invalid arguments: wait_agents targets must be a non-empty array")
    }
  } finally { await team.dispose() }
})

it("delivers one terminal lifecycle notification on worker timeout", async () => {
  const stops: string[] = []
  const { team, model } = setup({ workerTimeoutMs: 80, lifecycleHooks: {
    SubagentStop: [{ handler(input) { stops.push(input.hookEventName) } }],
  } })
  model.delay = 180
  try {
    await team.spawn(request)
    expect(await team.awaitWorker("worker", { timeoutMs: 2000 })).toBeUndefined()
    expect(stops).toEqual(["SubagentStop"])
  } finally { await team.dispose() }
})

it("retains rejected mailbox setup metadata and publishes the setup failure", async () => {
  const { team } = setup({ team: { maxMailboxBytes: 1 } })
  const events: string[] = []
  try {
    team.team.subscribe(event => {
      if (event.type === "team-timeline") events.push(event.kind)
    })
    await expect(team.spawn(request)).rejects.toMatchObject({
      name: "Error", message: "A2A team reached its 1-byte mailbox limit",
    })
    expect(events).toContain("spawn-failed")
    expect(team.snapshot().members.find(member => member.name === "worker"))
      .toMatchObject({ status: "failed", attached: false, runs: 0 })
  } finally { await team.dispose() }
})

it("settles the admitted run when the host disposes before dispatch", async () => {
  const { team } = setup()
  const events: string[] = []
  team.team.subscribe(event => {
    if (event.type === "team-timeline") events.push(event.kind)
  })
  try { await team.spawn(request) } finally { await team.dispose() }
  expect(events.slice(-4)).toEqual(["member-settled", "slot-released", "worker-settled", "member-closed"])
})

it("keeps both generations for a wait started during an interrupt", async () => {
  const { team, model } = setup({ modelToolSurface: "lean", lifecycleHooks: {
    SubagentStart: [{ handler() {} }], SubagentStop: [{ handler() {} }],
  } })
  model.workerDelay = 100
  model.calls.push(["spawn_agent", request], ["send_input", { target: "worker", message: "new", interrupt: true }],
    ["wait_agents", { targets: ["worker"] }])
  const texts: string[] = []
  try {
    await team.run("work", { onEvent(event) {
      if (event.type === "tool-result") {
        for (const block of event.result.content) if (block.type === "text") texts.push(block.text)
      }
    } })
    expect(JSON.parse(texts[2]!).results).toEqual([
      { target: "worker", status: "cancelled", partial_result: "", error: "work redirected" },
      { target: "worker", status: "completed", result: "ok" },
    ])
  } finally { await team.dispose() }
})

it("rejects roles that are not an array", () => {
  expect(() => setup({ roles: 3 as never })).toThrow(TypeError)
})

it("lets the lead wait for an immediate result without lifecycle hooks", async () => {
  const { team, model } = setup({ modelToolSurface: "lean", lifecycleHooks: undefined })
  model.calls.push(["spawn_agent", request], ["wait_agents", { targets: ["worker"] }])
  const texts: string[] = []
  try {
    await team.run("work", { onEvent(event) {
      if (event.type === "tool-result") {
        for (const block of event.result.content) if (block.type === "text") texts.push(block.text)
      }
    } })
    expect(JSON.parse(texts[1]!).results).toEqual([{ target: "worker", status: "completed", result: "ok" }])
  } finally { await team.dispose() }
})

it("protects a remote link until its cancelled transport actually returns", async () => {
  const { team } = setup()
  const controller = new AbortController()
  let resume!: () => void
  const pending = new Promise<void>(resolve => { resume = resolve })
  const unlink = team.team.linkAgent({ name: "remote", transport: {
    agentId: "peer", protocol: "fixture",
    async send() {
      controller.abort(new Error("cancelled"))
      await pending
      return { kind: "message", succeeded: true, text: "ok", contextId: "ctx" }
    },
  } })
  try {
    await expect(team.team.sendMessage({ from: "lead", target: "remote", message: "work",
      delivery: "wakeup", signal: controller.signal })).rejects.toThrow("cancelled")
    expect(unlink).toThrow("cannot unlink running A2A member 'remote'")
  } finally {
    resume()
    await new Promise(resolve => setTimeout(resolve, 10))
    await team.dispose()
  }
})

it.each(["start", "beforeCompletion"])("closes during %s with one stop and no committed answer", async phase => {
  const stops: string[] = []
  let close: Promise<unknown> | undefined
  const cancel = () => { close = team.closeWorker("worker") }
  const { team } = setup({
    lifecycleHooks: {
      SubagentStart: [{ handler() { if (phase === "start") cancel() } }],
      SubagentStop: [{ handler(input) { stops.push(input.lastAssistantMessage) } }],
    },
    workerSessionOptions: { hooks: {
      beforeCompletion() { if (phase === "beforeCompletion") cancel() },
    } },
  })
  try {
    await team.spawn(request)
    await team.awaitWorker("worker", { timeoutMs: 2000 })
    await close
    expect(close).toBeDefined()
    expect(stops).toEqual([""])
  } finally { await team.dispose() }
})

it("does not count wake mail as a timeline row or release the slot before run end", async () => {
  const { team } = setup()
  const rows: string[] = []
  try {
    team.team.subscribe(event => {
      if (event.type === "team-timeline") rows.push(event.kind)
      if (event.type === "member-run-end") rows.push(event.type)
    })
    await team.spawn(request)
    await team.awaitWorker("worker")
    const before = team.snapshot().sequence
    await team.team.followup("lead", "worker", "more")
    await team.team.whenIdle("worker")
    expect(team.snapshot().sequence).toBe(before + 4)
  } finally { await team.dispose() }
  expect(rows.slice(-3)).toEqual(["member-run-end", "slot-released", "member-closed"])
})

it("does not notify stop when close wins before worker startup", async () => {
  const stops: string[] = []
  const { team, model } = setup({ lifecycleHooks: {
    SubagentStart: [{ handler() { stops.push("start") } }],
    SubagentStop: [{ handler() { stops.push("stop") } }],
  } })
  try {
    await team.spawn(request)
    await team.closeWorker("worker")
    expect(stops).toEqual([])
    expect(model.requests).toHaveLength(0)
  } finally { await team.dispose() }
})
