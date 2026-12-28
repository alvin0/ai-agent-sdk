import { expect, it } from "vitest"
import { openScript, type Script } from "./team-script-fixture.ts"

// How a team with `collaboration` meets: its lead goes on when nobody works any more, or when the time
// is over. These rules come from the TypeScript implementation, and this file passes on its sources too.
const task = (name: string) => ["spawn_agent", { name, task: `Do ${name}.` }] as const
const send = (target: string) => ["send_input", { target, message: "More." }] as const
const slow = (ms: number) => ({ after: () => new Promise(resolve => setTimeout(resolve, ms)) })
const idle = "All collaboration members are idle. Read task_list for shared findings and any unfinished tasks, "
  + "then synthesize the answer or explicitly resume needed work."
const expired = "Collaboration join deadline expired. Active members, including pending workers, were cancelled; "
  + "read task_list and report unfinished work explicitly."
const running = (name: string) => `= {"target":"${name}","status":"running"}`
const accepted = (name: string) => `= {"target":"${name}","accepted":true}`

async function meet(script: Script, options: object = {}, invocation = {}) {
  const { team, log, events } = openScript(script, { collaboration: true, ...options })
  const answer = await team.run("Go.", invocation)
    .then(({ text }) => text, (error: Error) => `${error.name}: ${error.message}`)
  const members = team.team.members().map(member => member.name)
  await team.dispose()
  const read = (name: string) => log.filter(line => line.startsWith(`${name} `))
    .map(line => line.slice(line.indexOf(": ") + 2))
  const timeline = events.flatMap(event => event.type !== "team-timeline" ? []
    : event.kind === "budget" ? [[event.member, event.budget, event.action].join(" ")]
      : event.kind === "worker-settled" ? [[event.member, event.status].join(" ")] : [])
  return { answer, members, timeline, lead: read("lead"), read }
}

it("wakes the lead once, when all members are idle", async () => {
  const { answer, lead, timeline } = await meet({
    lead: [task("alpha"), task("beta")], alpha: [slow(20)], beta: [slow(60)] })
  expect(answer).toBe("lead 4")
  expect(lead).toEqual(["Go.", running("alpha"), running("beta"),
    `${idle} | from alpha: | notice(alpha completed alpha 1, beta completed beta 1)`])
  expect(timeline).toEqual(["alpha completed", "beta completed"])
})

it("meets again after the lead has resumed a member", async () => {
  const { lead, read, timeline } = await meet({ lead: [task("alpha"), undefined, send("alpha")], alpha: [slow(20)] })
  expect(lead.slice(2)).toEqual([`${idle} | from alpha: | notice(alpha completed alpha 1)`, accepted("alpha"),
    `${idle} | from alpha: | notice(alpha completed alpha 2)`])
  expect(read("alpha")).toEqual(["from lead: | Do alpha.", "from lead: | More."])
  expect(timeline).toEqual(["alpha completed", "lead peer-turns consumed", "alpha completed"])
})

it("lets members wake each other before the lead goes on", async () => {
  const { lead, read } = await meet({ lead: [task("alpha"), task("beta")],
    alpha: [{ ...slow(40), call: send("beta") }, slow(30)] })
  expect(lead).toHaveLength(4)
  expect(lead[3]).toContain("beta completed beta 2")
  expect(lead[3]).toContain("alpha completed alpha 2")
  expect(read("beta")).toEqual(["from lead: | Do beta.", "from alpha: | More."])
})

it("refuses a message after the last peer turn", async () => {
  const { lead, read, timeline } = await meet({ lead: [task("alpha"), send("alpha"), send("alpha")],
    alpha: [slow(40)] }, { collaboration: { maxPeerTurnsPerPair: 1 } })
  expect(lead[3]).toContain("= [TOOL_FAILED] peer turn limit reached; publish findings on the task board")
  expect(read("alpha")).toEqual(["from lead: | Do alpha.", "from lead: | More."])
  expect(timeline.slice(0, 2)).toEqual(["lead peer-turns consumed", "lead peer-turns exhausted"])
})

it("dismisses the members that work at the deadline", async () => {
  const { answer, lead, members, timeline } = await meet({ lead: [task("alpha")], alpha: [slow(5000)] },
    { collaboration: { joinTimeoutMs: 40 } })
  expect(answer).toBe("lead 3")
  expect(lead.at(-1)).toBe(`notice(alpha cancelled ) | ${expired}`)
  expect(members).toEqual(["lead"])
  expect(timeline).toEqual(["alpha cancelled", "lead collaboration-join exhausted"])
})

it("tells the lead about a member that failed", async () => {
  const { lead, members, timeline } = await meet({ lead: [task("alpha")], alpha: [{ ...slow(20), fail: "model down" }] })
  expect(lead.at(-1)).toBe(`${idle} | from alpha: | notice(alpha failed )`)
  expect(members).toEqual(["lead", "alpha"])
  expect(timeline).toEqual(["alpha failed"])
})

it.each<[string, Script, object, string]>([
  ["the lead fails", { lead: [task("alpha"), { fail: "model down" }], alpha: [slow(5000)] }, {}, ""],
  ["the caller stops the run", { lead: [task("alpha")], alpha: [slow(5000)] }, { stop: 40 },
    "AgentRunError: model stream was aborted"],
])("closes the members when %s", async (_, script, { stop }: { stop?: number }, end) => {
  const { answer, lead, members, timeline } = await meet(script, {},
    stop === undefined ? {} : { signal: AbortSignal.timeout(stop) })
  expect(answer).toBe(end)
  expect(lead).toEqual(["Go.", running("alpha")])
  expect(members).toEqual(["lead"])
  expect(timeline).toEqual(["alpha cancelled"])
})
