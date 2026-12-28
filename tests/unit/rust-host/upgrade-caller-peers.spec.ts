import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentTeam, createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { Script, sleep } from "./upgrade-fixture"

function roster() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([], true))
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })
  const team = new AgentTeam({ minWaitTimeoutMs: 1 })
  const managed = createManagedAgentTeam({ registry, lead: agent("lead"), workerTemplate: agent("worker"),
    progressUpdates: false, modelToolSurface: "legacy", team })
  async function call(name: string, input: object, signal = new AbortController().signal) {
    const tool = team.toolsFor("lead").find(t => t.name === name)!
    try {
      const parsed = tool.parse ? tool.parse(input) : input
      return await tool.execute!(parsed, { signal, callId: "x" } as never)
    } catch (error) { return (error as Error).message }
  }
  return { team, managed, call }
}
type Wait = { settled: string[] | null; timedOut: boolean; agents: { name: string; status: string }[]
  results: { worker: string }[] }

async function join(mode: string) {
  const { team, managed, call } = roster()
  let release!: () => void, enter!: () => void
  const sent = new Promise<void>(resolve => { enter = resolve })
  const answer = new Promise<void>(resolve => { release = resolve })
  const unlink = team.linkAgent({ name: "p", transport: { protocol: "a2a", agentId: "p",
    async send() {
      enter()
      await answer
      if (mode === "fail") throw Error("unavailable")
      return { kind: "message", succeeded: true, text: "answer", contextId: "c" }
    },
  } })
  const sending = call("followup_task", { target: "p", message: "go" })
  try {
    await sent
    if (mode === "mixed") await managed.spawn({ name: "w", task: "do" })
    const targets = mode === "mixed" ? ["p", "w"] : ["p"]
    const control = new AbortController()
    const timeoutMs = mode === "timeout" ? 20 : 4000
    let settled = false, error
    const result = call("wait_agents", { targets, timeoutMs }, control.signal).then(x => { settled = true; return x })
    await sleep(3)
    const early = settled
    try { unlink() } catch (e) { error = (e as Error).message }
    if (mode === "abort") control.abort(Error("leaving"))
    if (mode !== "timeout") release()
    const value = await result as unknown as Wait | string
    release()
    await sending
    const page = await call("get_agent_result", { target: "p" }) as { result?: { text: string } }
    const detail = typeof value === "string" ? value : [value.timedOut, value.settled,
      value.agents.map(m => [m.name, m.status]), value.results.map(r => r.worker)]
    return JSON.stringify([early, error, detail, page.result?.text]).match(/.{1,70}/g)
  } finally { release(); await managed.dispose() }
}

it("waits on a live remote, alone or with a worker, up to cancellation or the deadline", async () => {
  const rows = []
  for (const mode of ["slow", "fail", "mixed", "abort", "timeout"]) rows.push(await join(mode))
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "[false,"cannot unlink running A2A member 'p'",[false,["p"],[["p","idle",
        ""]],[]],"answer"]",
      ],
      [
        "[false,"cannot unlink running A2A member 'p'",[false,["p"],[["p","fail",
        "ed"]],["p"]],""]",
      ],
      [
        "[false,"cannot unlink running A2A member 'p'",[false,["p","w"],[["w","",
        "idle"],["p","idle"]],["p","w"]],"answer"]",
      ],
      [
        "[false,"cannot unlink running A2A member 'p'","leaving","answer"]",
      ],
      [
        "[false,"cannot unlink running A2A member 'p'",[true,null,[["p","runnin",
        "g"]],[]],"answer"]",
      ],
    ]
  `)
})

it("records a woken session's answer and supplies the event callback", async () => {
  const { team, managed, call } = roster()
  const seen: string[] = []
  team.attach({ definition: { id: "a" }, conversationId: "conversation", isRunning: false,
    inject() { return 1 }, async whenIdle() {},
    async runPending(options: object) {
      seen.push(...Object.keys(options))
      return { text: "local result", outcome: { reason: { kind: "completed" } } }
    },
  } as never, { name: "local" })
  try {
    await call("followup_task", { target: "local", message: "go" })
    await team.whenIdle("local")
    expect([seen, team.members().find(m => m.name === "local")?.outcome]).toMatchInlineSnapshot(`
      [
        [
          "signal",
          "onEvent",
        ],
        {
          "kind": "completed",
          "text": "local result",
        },
      ]
    `)
  } finally { await managed.dispose() }
})

it("rejects unsupported wait modes by name", async () => {
  const { managed, call } = roster()
  try {
    const results = []
    for (const mode of ["any", "all"]) results.push(await call("wait_agents", { targets: ["p"], mode }))
    expect(results).toMatchInlineSnapshot(`
      [
        "wait_agents arguments contain unknown fields",
        "wait_agents arguments contain unknown fields",
      ]
    `)
  } finally { await managed.dispose() }
})

it("retains the transport payload even if a JavaScript transport forgot the success flag", async () => {
  const { team, managed, call } = roster()
  team.linkAgent({ name: "p", transport: {
    protocol: "a2a", agentId: "a", async send() { return { text: 5 } as never },
  } })
  try {
    await call("followup_task", { target: "p", message: "go" })
    const result = await call("wait_agents", { targets: ["p"], timeoutMs: 100 }) as unknown as Wait
    const page = team.toolsFor("lead").find(t => t.name === "get_agent_result")!
    const input = { target: "p" }
    const args = page.parse ? page.parse(input) : input
    const context = { signal: new AbortController().signal, callId: "read" }
    await expect(Promise.resolve().then(() => page.execute!(args, context as never))).rejects.toBeInstanceOf(TypeError)
    expect([team.members().find(m => m.name === "p")?.outcome, result.results]).toMatchInlineSnapshot(`
      [
        {
          "kind": "failed",
          "message": "Remote task failed",
          "text": 5,
        },
        [
          {
            "error": "Remote task failed",
            "status": "failed",
            "text": 5,
            "worker": "p",
          },
        ],
      ]
    `)
  } finally { await managed.dispose() }
})
