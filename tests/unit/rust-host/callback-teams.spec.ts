import { expect, it, vi } from "vitest"
import { defineTool } from "../../../packages/core/src/agent/index.ts"
import { openTeam } from "./callback-team-fixture.ts"

// The user code of one worker can answer with a value that no run accepts. The
// expected results come from the TypeScript implementation.
type Options = Record<string, unknown>

it("ends only the worker whose callback gives a wrong answer", async () => {
  const answers = new Map<string, unknown>([["bad", { kind: "deny", reason: 5 }], ["good", { kind: "allow" }]])
  const { team } = openTeam(worker => ({
    interceptors: [{ name: "policy", before: () => Promise.resolve(answers.get(worker)) }],
  }))
  for (const name of answers.keys()) await team.spawn({ name, task: "Check.", context: "fresh" })
  expect(await team.awaitWorker("good")).toMatchObject({ succeeded: true, text: "good done" })
  expect(await team.awaitWorker("bad")).toBeUndefined()
  await expect(team.run("Summarize.")).resolves.toMatchObject({ text: "lead done" })
  await team.dispose()
})

const offline = () => { throw Object.assign(new Error("host is offline"), { code: "HOST_OFFLINE" }) }

it.each<[string, Options]>([
  ["a tool interceptor", { interceptors: [{ name: "policy", before: offline }] }],
  ["a step hook", { hooks: { beforeStep: offline } }],
  ["a hook that follows the answer", { hooks: { onTurnEnd: offline } }],
])("tells the lead why %s ended a worker", async (_, options) => {
  const { team, model } = openTeam(() => options)
  await team.spawn({ name: "worker", task: "Check.", context: "fresh" })
  expect(await team.awaitWorker("worker")).toBeUndefined()
  expect(team.workers().find(worker => worker.name === "worker")).toMatchObject({
    status: "failed", error: "host is offline",
  })
  await team.run("Summarize.")
  expect(model.read.at(-1)).toContain("host is offline")
  await team.dispose()
})

it.each<[string, () => unknown]>([
  ["a message without a readable field", () => ({ get content() { throw new Error("no content") } })],
  ["a message that refuses JSON", () => ({ role: "user", toJSON() { throw new Error("no JSON") } })],
  ["a text", () => "private note"],
])("keeps the reply of a worker apart from %s in the same batch", async (_, message) => {
  let open = () => {}
  const together = new Promise<void>(resolve => { open = resolve })
  let arrived = 0
  const { team, model } = openTeam(worker => ({ hooks: { beforeStep: async () => {
    if (++arrived === 2) open()
    await together
    return worker === "bad" ? { kind: "proceed", messages: [message()] } : { kind: "proceed" }
  } } }))
  await Promise.all(["bad", "good"].map(name => team.spawn({ name, task: "Check.", context: "fresh" })))
  expect(await team.awaitWorker("good")).toMatchObject({ succeeded: true, text: "good done" })
  expect(await team.awaitWorker("bad")).toBeUndefined()
  await team.run("Summarize.")
  expect(model.read.join()).not.toContain("private note")
  await team.dispose()
})

it("does not tell the lead what an object holds that is no error", async () => {
  const beforeStep = () => { throw { message: "private detail" } }
  const { team, model } = openTeam(() => ({ hooks: { beforeStep } }))
  await team.spawn({ name: "worker", task: "Check.", context: "fresh" })
  expect(await team.awaitWorker("worker")).toBeUndefined()
  await team.run("Summarize.")
  expect(model.read.at(-1)).toContain("[object Object]")
  expect(model.read.at(-1)).not.toContain("private detail")
  await team.dispose()
})

it.each<[string, (fail: () => never) => unknown]>([
  ["throws", fail => fail()],
  ["rejects", fail => Promise.resolve().then(fail)],
])("frees the name of a worker when the options factory %s", async (_, answer) => {
  let calls = 0
  const { team, model } = openTeam(() => (calls++ === 0
    ? answer(() => { throw new Error("no credentials") })
    : {}) as Options)
  const request = { name: "worker", task: "Check.", context: "fresh" as const }
  await expect(team.spawn(request)).rejects.toThrow("no credentials")
  expect(team.workers()).toEqual([])
  await expect(team.awaitWorker("worker")).rejects.toThrow("unknown managed worker 'worker'")
  await team.spawn(request)
  expect(await team.awaitWorker("worker")).toMatchObject({ succeeded: true, text: "worker done" })
  await team.run("Summarize.")
  expect(model.read.join()).not.toContain("no credentials")
  await team.dispose()
})

it("gives a worker the last tool with a name", async () => {
  const ran: string[] = []
  const named = (id: string) => defineTool({
    name: "check", description: "Check.", parameters: { type: "object" }, execute: () => { ran.push(id); return id },
  })
  const { team } = openTeam(() => ({ tools: [named("first"), named("second")] }))
  await team.spawn({ name: "worker", task: "Check.", context: "fresh" })
  expect(await team.awaitWorker("worker")).toMatchObject({ succeeded: true })
  expect(ran).toEqual(["second"])
  await team.dispose()
})

it("encodes the replies of each worker on its own", async () => {
  let open = () => {}
  const together = new Promise<void>(resolve => { open = resolve })
  let arrived = 0
  let encoded = 0
  const message = (worker: string) => {
    const source = { kind: "app", producer: "test" }
    const plain = { id: worker, role: "user", content: [{ type: "text", text: "Hint." }], source }
    return { ...plain, toJSON() {
      if (worker === "bad" || encoded++ > 0) throw new Error("no JSON")
      return plain
    } }
  }
  const { team } = openTeam(worker => ({ hooks: { beforeStep: async () => {
    if (++arrived === 2) open()
    await together
    return arrived > 2 ? { kind: "proceed" } : { kind: "proceed", messages: [message(worker)] }
  } } }))
  await Promise.all(["good", "bad"].map(name => team.spawn({ name, task: "Check.", context: "fresh" })))
  expect(await team.awaitWorker("good")).toMatchObject({ succeeded: true, text: "good done" })
  expect(await team.awaitWorker("bad")).toBeUndefined()
  await team.dispose()
})

it.each([true, false])("counts a queued worker whose setup fails (join: %s)", async (join) => {
  const spawn = { tasks: ["good", "bad"].map(name => ({ name, task: "Check." })), ...(join ? { join } : {}) }
  const { team, model } = openTeam(
    worker => worker === "bad" ? Promise.reject(new Error("no credentials")) as never : {},
    [["spawn_agents", spawn]], { delegationMode: "proactive", maxWorkers: 1, maxQueued: 2 })
  await team.run("Go.")
  const coverage = JSON.stringify('"coverage":{"completed":1,"failed":["bad"],"pending":[],"deficit":["bad"]}')
  await vi.waitFor(() => expect(model.read.at(-1)).toContain(coverage.slice(1, -1)))
  await team.dispose()
})
