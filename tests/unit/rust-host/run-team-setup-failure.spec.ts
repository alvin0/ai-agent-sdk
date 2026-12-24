import { expect, it, vi } from "vitest"
import { openTeam } from "./callback-team-fixture.ts"

// The TypeScript implementation did not know a worker before its setup was
// done. Here a call can name it, so the end of the setup must settle that call.
function closed() {
  let open = () => {}
  const passed = new Promise<void>(resolve => { open = resolve })
  return { passed, open: () => { open() } }
}

function held() {
  const { passed: gate, open } = closed()
  const options = (worker: string) => worker === "first" ? {} : gate.then(() => {
    if (worker === "bad") throw new Error("no credentials")
    return { compaction: false }
  }) as never
  return { options, open }
}

const spawn = (name: string) => ({ name, task: "Check.", context: "fresh" as const })
const pause = () => new Promise(resolve => setTimeout(resolve, 20))
const wait = (...targets: string[]) => ["wait_agents", { targets }] as const
const send = (extra: object) => ["send_input", { target: "bad", message: "More.", ...extra }] as const
const setups = [
  ["legacy", [wait("bad")], '"settled":["bad"]'],
  ["legacy", [wait("bad", "good")], '"settled":["bad","good"]'],
  ["lean", [wait("bad")], '"results":[]'],
  ["lean", [send({}), wait("bad")], '"results":[]'],
  ["lean", [send({ interrupt: true })], "unknown worker 'bad'"],
] as const

it.each(setups)("ends the calls that name a worker whose setup fails (%s %j)", async (surface, script, answer) => {
  const { options, open } = held()
  const { team, model } = openTeam(options, script, {
    delegationMode: "proactive", maxWorkers: 3, modelToolSurface: surface,
  })
  await team.spawn(spawn("first"))
  await team.awaitWorker("first")
  const bad = team.spawn(spawn("bad")).catch((error: Error) => error.message)
  const good = team.spawn(spawn("good"))
  const turn = team.run("Go.")
  await pause()
  open()
  expect(await bad).toBe("no credentials")
  expect(await good).toMatchObject({ name: "good" })
  await turn
  expect(model.read.join()).toContain(JSON.stringify(answer).slice(1, -1))
  expect(await team.awaitWorker("good")).toMatchObject({ succeeded: true, text: "good done" })
  expect(team.workers().map(worker => worker.name)).toEqual(["first", "good"])
  await team.dispose()
})

it.each([
  ["spawn_agent", { name: "bad", task: "Check." }, "worker setup cancelled"],
  ["spawn_agents", { tasks: ["bad", "good"].map(name => ({ name, task: "Check." })), join: true }, '"deficit":["bad"]'],
])("ends %s when somebody closes its worker during the setup", async (tool, input, answer) => {
  const { options, open } = held()
  const { team, model } = openTeam(options, [[tool, input]], { delegationMode: "proactive" })
  const turn = team.run("Go.")
  await pause()
  await team.closeWorker("bad")
  open()
  await turn
  expect(model.read.join()).toContain(JSON.stringify(answer).slice(1, -1))
  await team.dispose()
})

it.each([
  ["good", "bad"], ["bad", "good"],
])("ends a join when the setups of %s and %s end together", async (...order) => {
  const gates = new Map(["early", "good", "bad"].map(name => [name, closed()]))
  const options = (worker: string) => gates.get(worker)!.passed.then(() => {
    if (worker === "bad") throw new Error("no credentials")
    return { compaction: false }
  }) as never
  const tasks = ["good", "early", "bad"].map(name => ({ name, task: "Check." }))
  const { team, model } = openTeam(options, [["spawn_agents", { tasks, join: true }]], {
    delegationMode: "proactive", maxWorkers: 2, maxQueued: 4,
  })
  const turn = team.run("Go.")
  await pause()
  gates.get("early")!.open()
  await vi.waitFor(() => expect(team.workers().find(worker => worker.name === "early")?.status).toBe("completed"))
  await pause()
  for (const name of order) gates.get(name)!.open()
  await turn
  expect(model.read.join()).toContain(JSON.stringify('"completed":2,"failed":["bad"],"pending":[]').slice(1, -1))
  await team.dispose()
})
