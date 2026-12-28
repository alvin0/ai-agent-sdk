import { expect, it } from "vitest"
import { gate, openScript, type Script } from "./team-script-fixture.ts"

// A worker belongs to the team when its setup is done. Before that nobody can address it. These rules
// come from the TypeScript implementation, and this file passes on its sources too.
const both = ["spawn_agents", { tasks: ["alpha", "beta"].map(name => ({ name, task: `Do ${name}.` })) }] as const
const mail = { from: "lead", target: "beta", message: "More.", delivery: "wakeup" } as const
const queue = { maxWorkers: 1, maxQueued: 2 }
const unknown = "= [TOOL_FAILED] unknown worker 'beta'"
const lines = (log: readonly string[], name: string) => log.filter(line => line.startsWith(name))
  .map(line => line.slice(line.indexOf(": ") + 2))

it.each([["lean", {}], ["legacy", { compatibilityTools: true }]])(
  "hides a queued worker from the %s tools and from the host", async (_, options) => {
    const looked = gate()
    const working = gate()
    const { team, log, events } = openScript({
      lead: [both, ["send_input", { target: "beta", message: "More." }], ["close_agent", { target: "beta" }],
        ["wait_agents", { targets: ["beta"] }], ["get_agent_result", { target: "beta" }],
        { after: () => { looked.open(); return working.passed() } }],
      alpha: [{ after: looked.passed }],
    }, { ...queue, ...options })
    const run = team.run("Go.")
    await looked.passed()
    expect(team.workers().map(worker => worker.name)).toEqual(["alpha"])
    expect(team.team.members().map(member => member.name)).toEqual(["lead", "alpha"])
    await expect(team.closeWorker("beta")).rejects.toThrow("unknown managed worker 'beta'")
    await expect(team.team.sendMessage(mail)).rejects.toThrow("unknown A2A member 'beta'")
    await new Promise(resolve => setTimeout(resolve, 20))
    working.open()
    await run
    const answers = lines(log, "lead")
    expect(answers.slice(2, 5)).toEqual([unknown, unknown, unknown])
    expect(answers[5]).toContain(unknown)
    expect(answers.at(-1)).toContain("notice(alpha completed alpha 1, beta completed beta 1)")
    expect(lines(log, "beta")).toEqual(["from lead: | Do beta."])
    const spawns = events.flatMap(event => event.type === "team-timeline" && "member" in event
      && /^(spawn|member-started|slot)/.test(event.kind) ? [`${event.kind} ${event.member}`] : [])
    const spawn = (name: string) => ["spawn-requested", "member-started", "spawn-accepted", "slot-released"]
      .map(kind => `${kind} ${name}`)
    expect(spawns).toEqual(["member-started lead", ...spawn("alpha"), ...spawn("beta")])
    await team.dispose()
  })

// The model reads whether other workers are still at work. A queued one has joined when a busy lead
// reads the report, and has not when the report wakes an idle lead.
it.each<[string, Script, string]>([
  ["busy", { lead: [both, { after: () => new Promise(resolve => setTimeout(resolve, 60)) }],
    alpha: [{ after: () => new Promise(resolve => setTimeout(resolve, 20)) }],
    beta: [{ after: () => new Promise(resolve => setTimeout(resolve, 80)) }] }, 'remaining: ["beta"]'],
  ["idle", { lead: [both], alpha: [{ after: () => new Promise(resolve => setTimeout(resolve, 60)) }] },
    "All workers settled"],
])("tells a %s lead who is still at work", async (_, script, text) => {
  const { team, inputs } = openScript(script, queue)
  await team.run("Go.")
  const notices = inputs.flatMap(input => /Managed worker settlement[^]*/.exec(input) ?? [])
  expect(notices).toHaveLength(2)
  expect(notices[0]).toContain(text)
  expect(notices[1]).toContain("All workers settled")
  await team.dispose()
})
