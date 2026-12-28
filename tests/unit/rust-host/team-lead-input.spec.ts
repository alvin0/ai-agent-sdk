import { expect, it } from "vitest"
import { gate, openScript, type Script, type Turn } from "./team-script-fixture.ts"

// What a lead reads when messages and reports arrive during its last answer, and which run reads them.
// These rules come from the TypeScript implementation, and this file passes on its sources too.
const task = (name: string) => ["spawn_agent", { name, task: `Do ${name}.` }] as const
const send = (target: string, message = "Found.") => ["send_input", { target, message }] as const
const slow = (ms: number): Turn => ({ after: () => new Promise(resolve => setTimeout(resolve, ms)) })
const idle = "All collaboration members are idle. Read task_list for shared findings and any unfinished tasks, "
  + "then synthesize the answer or explicitly resume needed work."
const coverage = 'Managed batch settlement: {"coverage":{"completed":2,"failed":[],"pending":[],"deficit":[]}}'
const both = "from alpha: | notice(alpha completed alpha 1, beta completed beta 1)"
const batch = ["spawn_agents", { tasks: ["alpha", "beta"].map(name => ({ name, task: `Do ${name}.` })), join: false }] as const

async function run(script: Script, options: object = {}) {
  const { team, log } = openScript(script, options)
  const { text } = await team.run("Go.")
  const lead = team.team.members().find(member => member.name === "lead")
  const requests = log.filter(line => line.startsWith("lead ")).map(line => line.slice(line.indexOf(": ") + 2))
  await team.dispose()
  return { text, requests, outcome: lead?.outcome?.kind }
}

it.each<[string, object, string]>([
  ["a team", {}, `${coverage} | ${both}`],
  ["a collaborating team", { collaboration: true }, `${coverage} | ${idle} | ${both}`],
])("gives the lead of %s everything in one request when a batch ends during its answer", async (_, options, last) => {
  const { requests, text } = await run({ lead: [batch, slow(150)], alpha: [slow(20)], beta: [slow(60)] }, options)
  expect(requests).toHaveLength(3)
  expect(requests[2]).toBe(last)
  expect(text).toBe("lead 3")
})

it("asks for a synthesis after a message of a worker that the lead has already read", async () => {
  const { requests, outcome } = await run({ lead: [task("alpha"), slow(60)], alpha: [{ call: send("lead") }] },
    { collaboration: true })
  expect(requests[2]).toBe(`from alpha: | Found. | ${idle} | from alpha: | notice(alpha completed alpha 2)`)
  expect(requests).toHaveLength(3)
  expect(outcome).toBe("completed")
})

it("keeps the place of a worker that settled first and then worked again", async () => {
  const { requests } = await run({ lead: [task("alpha"), task("beta")],
    alpha: [{ ...slow(60), call: send("beta", "More.") }, slow(60)], beta: [slow(20), slow(20)] }, { collaboration: true })
  expect(requests.at(-1)).toContain("notice(beta completed beta 2, alpha completed alpha 2)")
})

it("runs the lead for a message that wakes it while its workers go on", async () => {
  const answering = gate()
  const sent = gate()
  const read = gate()
  const { team, log } = openScript({
    lead: [task("alpha"), { after: () => { answering.open(); return sent.passed() } }, { after: () => { read.open(); return Promise.resolve() } }],
    alpha: [{ after: () => read.passed() }],
  })
  const response = team.run("Go.")
  await answering.passed()
  await team.team.sendMessage({ from: "alpha", target: "lead", message: "Mail.", delivery: "wakeup" })
  sent.open()
  expect((await response).text).toBe("lead 4")
  expect(log.filter(line => line.startsWith("lead ")).slice(2)).toEqual([
    "lead 3: from alpha: | Mail.", "lead 4: from alpha: | notice(alpha completed alpha 1)"])
  await team.dispose()
})

it("returns the receipt of a message that the host sends between members", async () => {
  const { team } = openScript({ lead: [task("alpha")] }, { collaboration: { maxPeerTurnsPerPair: 2 } })
  await team.run("Go.")
  const { collaboration } = team
  if (collaboration === undefined) throw new Error("no collaboration")
  await expect(collaboration.send("nobody", "alpha", "Hi.")).rejects.toThrow("unknown collaboration member 'nobody'")
  // A refused message costs a credit too.
  await expect(collaboration.send("lead", "alpha", "")).rejects.toThrow(/^message must be a non-empty string$/)
  expect(await collaboration.send("lead", "alpha", "Hi.")).toMatchObject({
    status: "accepted", delivery: "wakeup", target: "alpha" })
  await team.whenQuiet()
  await expect(collaboration.send("lead", "alpha", "Hi.")).rejects.toMatchObject({ code: "TEAM_PEER_TURN_LIMIT" })
  await team.dispose()
  await expect(collaboration.send("lead", "alpha", "Hi.")).rejects.toThrow("managed agent team disposed")
})
