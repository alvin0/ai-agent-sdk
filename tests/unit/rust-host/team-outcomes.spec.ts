import { expect, it } from "vitest"
import type { AgentTeamEvent } from "../../../packages/core/src/agent/index.ts"
import { gate, openScript, type Turn } from "./team-script-fixture.ts"

// How the runs of a team end and who reads about it. These rules come from the TypeScript
// implementation, and this file passes on its sources too.
const task = (name: string) => ["spawn_agent", { name, task: `Do ${name}.` }] as const
const both = ["spawn_agents", { tasks: ["alpha", "beta"].map(name => ({ name, task: `Do ${name}.` })) }] as const
const wait: Turn = { call: ["wait_agents", {}] }
const more: Turn = { call: ["send_input", { target: "alpha", message: "More." }] }
const mail = (target: string) => ({ from: "lead", target, message: "More.", delivery: "wakeup" as const })
type Kind = "task" | "input" | "message"

// Alpha answers its task, an input of the lead or a message of the host with this turn.
async function answered(kind: Kind, turn: Turn) {
  const lead = kind === "input" ? [task("alpha"), wait, more, wait] : [task("alpha")]
  const opened = openScript({ lead, alpha: kind === "task" ? [turn] : [undefined, turn] })
  await opened.team.run("Go.")
  if (kind === "message") {
    await opened.team.team.sendMessage(mail("alpha"))
    await opened.team.whenQuiet()
  }
  return opened
}

const failed = (message: string, rest: object = {}) => ({ kind: "failed", message, ...rest })
const limit = "the model stopped at its output limit"
const refused = "member run did not complete (max-tokens)"
const status = "failed"
const part: Turn = { text: "Part.", end: "max-tokens" }
const nothing: Turn = { text: "", end: "max-tokens" }
const blank: Turn = { text: " ", end: "max-tokens" }
const broken: Turn = { fail: "model down" }

// The outcome of the member, then the text and the success of the result that the worker keeps.
it.each<[Kind, Turn, object, [string, boolean]?]>([
  ["task", part, failed(limit, { status, text: "Part." }), ["Part.", false]],
  ["task", nothing, failed(limit, { status })],
  ["task", blank, failed(limit, { status })],
  ["task", broken, failed("model down", { status })],
  ["task", { text: "" }, { kind: "completed", text: "" }, ["", false]],
  ["input", part, failed(limit, { text: "Part." }), ["Part.", false]],
  ["input", nothing, failed(limit), ["", false]],
  ["input", blank, failed(limit, { text: " " }), [" ", false]],
  ["input", broken, failed("model down"), ["", false]],
  ["input", { text: "" }, { kind: "completed", text: "" }, ["", true]],
  ["message", part, failed(refused, { text: "Part." }), ["Part.", false]],
  ["message", nothing, failed(refused)],
  ["message", blank, failed(refused, { text: " " }), [" ", false]],
  ["message", broken, failed("model down")],
  ["message", { text: "" }, failed("member run did not complete (completed)")],
])("keeps how the answer to a %s ended after %o", async (kind, turn, outcome, kept) => {
  const { team, log } = await answered(kind, turn)
  const members = team.team.members() as readonly { name: string; outcome?: object }[]
  expect(members.find(({ name }) => name === "alpha")?.outcome).toEqual(outcome)
  const [{ result, error } = {} as never] = team.workers()
  expect(result && [result.text, result.succeeded]).toEqual(kept)
  expect(error).toBe("message" in outcome ? outcome.message : undefined)
  const text = kind === "task" ? turn.text?.trim() : turn.text
  if (kind !== "input") expect(log.at(-1)).toContain(`notice(alpha ${error === undefined ? "completed" : status} ${text ?? ""})`)
  await team.dispose()
})

const runs = (events: readonly AgentTeamEvent[]) => events.flatMap(event => {
  if (event.type === "team-timeline") return event.kind === "lead-yielded" ? [`yield ${event.reason}`] : []
  if (!event.type.startsWith("member-run-") || !("member" in event)) return []
  const { response, error } = event as { error?: string; response?: { text: string; outcome: { reason: { kind: string } } } }
  const end = response === undefined ? "" : ` ${response.outcome.reason.kind} "${response.text}"`
  return [`${event.type.slice(11)} ${event.member}${end}${error === undefined ? "" : `: ${error}`}`]
})

it.each([
  ["without observers", {}], ["with an observer of the workers", { onWorkerEvent: () => {} }],
  ["with an observer of the team", { team: { onAgentEvent: () => {} } }],
])("gives the response of a run that a message started, %s", async (_, options) => {
  const { team } = openScript({ lead: [task("alpha")], alpha: [undefined, undefined, broken] }, options)
  await team.run("Go.")
  const events: AgentTeamEvent[] = []
  team.team.subscribe(event => { events.push(event) })
  for (let turn = 0; turn < 2; turn++) {
    await team.team.sendMessage(mail("alpha"))
    await team.whenQuiet()
  }
  expect(runs(events)).toEqual([
    "start alpha", 'end alpha completed "alpha 2"', "start lead", 'end lead completed "lead 4"',
    "start alpha", 'error alpha error "": model down', "start lead", 'end lead completed "lead 5"',
  ])
  await team.dispose()
})

it("keeps the failure of the lead until its next good run", async () => {
  const { team, events } = openScript({ lead: [undefined, broken] })
  await team.run("Go.")
  team.steer("More.")
  const failure = "Lead synthesis failed: model down"
  await expect(team.whenQuiet()).rejects.toThrow(failure)
  await expect(team.whenQuiet()).rejects.toThrow(failure)
  expect((await team.run("Again.")).text).toBe("lead 3")
  await team.whenQuiet()
  expect(runs(events)).toEqual(["start lead", 'error lead error "": model down'])
  await team.dispose()
})

it.each<[string, Turn, readonly string[]]>([
  ["a model error", broken, ['error lead error "": model down']],
  ["the token limit", part, ["yield capacity", 'end lead max-tokens "Part."']],
  ["an empty answer", { text: "" }, ["yield workers", 'end lead completed ""']],
])("goes on with the next worker after %s of the lead", async (_, turn, end) => {
  const ended = gate()
  const { team, events } = openScript({ lead: [both, undefined, turn], beta: [{ after: ended.passed }] })
  team.team.subscribe(event => { if (event.type.startsWith("member-run-e")) ended.open() })
  expect((await team.run("Go.")).text).toBe("lead 4")
  expect(runs(events)).toEqual(["yield workers", "start lead", ...end, "start lead", 'end lead completed "lead 4"'])
  await team.whenQuiet()
  await team.dispose()
})
