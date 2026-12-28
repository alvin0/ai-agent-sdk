import { expect, it } from "vitest"
import { gate, openScript, type Script, type Turn } from "./team-script-fixture.ts"

// Which model request reads a message or a result, and how many requests that costs. These rules come
// from the TypeScript implementation, and this file passes on its sources too.
const task = (name: string) => ["spawn_agent", { name, task: `Do ${name}.` }] as const
const wait: Turn = { call: ["wait_agents", {}] }
const mail = (message: string, target = "alpha") => ({ from: "lead", target, message, delivery: "wakeup" as const })
const of = (log: readonly string[], name: string) => log.filter(line => line.startsWith(name))

function lateMail(lead: Script["lead"], options?: object) {
  const working = gate()
  const sent = gate()
  const opened = openScript({ lead, alpha: [{ after: () => { working.open(); return sent.passed() } }] }, options)
  const send = async (...texts: string[]) => {
    await working.passed()
    for (const text of texts) await opened.team.team.sendMessage(mail(text))
    sent.open()
  }
  return { ...opened, send }
}

it("runs a worker again when a message came too late for its run, and reports once", async () => {
  const { team, log, send } = lateMail([task("alpha")])
  const [, response] = await Promise.all([send("One.", "Two."), team.run("Go.")])
  expect(of(log, "alpha")).toEqual(["alpha 1: from lead: | Do alpha.", "alpha 2: from lead: | One. | from lead: | Two."])
  expect(log.at(-1)).toBe("lead 3: from alpha: | notice(alpha completed alpha 2)")
  expect(response.text).toBe("lead 3")
  await team.dispose()
})

it("gives a waiting lead both results of a worker that runs again", async () => {
  const { team, log, send } = lateMail([task("alpha"), wait])
  await Promise.all([send("One."), team.run("Go.")])
  const [spawned, joined] = of(log, "lead").slice(1)
  expect(spawned).toBe('lead 2: = {"target":"alpha","status":"running"}')
  const results = ["alpha 1", "alpha 2"].map(result => ({ target: "alpha", status: "completed", result }))
  expect(joined).toBe(`lead 3: = ${JSON.stringify({ results, timed_out: false })}`)
  expect(of(log, "lead")).toHaveLength(3)
  await team.dispose()
})

it("ends a batch with the first result of a worker and reports the next one", async () => {
  const tasks = [{ name: "alpha", task: "Do alpha." }]
  const { team, log, send } = lateMail([["spawn_agents", { tasks, join: true }]])
  await Promise.all([send("One."), team.run("Go.")])
  expect(of(log, "lead")[1]).toContain('"coverage":{"completed":1,"failed":[],"pending":[],"deficit":[]}')
  expect(of(log, "lead")[1]).toContain('"result":"alpha 1"')
  expect(of(log, "lead").slice(2)).toEqual(["lead 3: from alpha: | notice(alpha completed alpha 2)"])
  await team.dispose()
})

it("answers the messages that a host sends in a row with one run", async () => {
  const { team, log } = openScript({ lead: [task("alpha")] })
  await team.run("Go.")
  for (const text of ["One.", "Two.", "Three."]) await team.team.sendMessage(mail(text))
  await team.whenQuiet()
  expect(of(log, "alpha").slice(1)).toEqual([
    "alpha 2: from lead: | One. | from lead: | Two. | from lead: | Three.",
  ])
  await team.dispose()
})

it("lets the lead read a report before its answer ends the run", async () => {
  const settled = gate()
  const { team, log, events } = openScript({ lead: [task("alpha"), { after: settled.passed }] }, {
    team: { onEvent: (event: { kind?: string }) => {
      events.push(event as never)
      if (event.kind === "worker-settled") settled.open()
    } },
  })
  const response = await team.run("Go.")
  expect(of(log, "lead").slice(2)).toEqual(["lead 3: from alpha: | notice(alpha completed alpha 1)"])
  expect(response.text).toBe("lead 3")
  const starts = events.filter(event => event.type === "team-timeline" && event.kind === "member-started")
  expect(starts.map(event => "member" in event ? event.member : "").sort()).toEqual(["alpha", "lead"])
  await team.dispose()
})

it("tells the lead about a batch whose queued worker cannot start", async () => {
  const tasks = ["alpha", "beta"].map(name => ({ name, task: `Do ${name}.` }))
  const { team, log, events } = openScript({ lead: [["spawn_agents", { tasks }]] }, {
    maxWorkers: 1, maxQueued: 2,
    workerSessionOptionsFactory: ({ name }: { name: string }) => {
      if (name === "beta") throw new Error("no credentials")
      return { compaction: false }
    },
  })
  await team.run("Go.")
  const coverage = { completed: 1, failed: ["beta"], pending: [], deficit: ["beta"] }
  expect(log.join("\n")).toContain(`Managed batch settlement: ${JSON.stringify({ coverage })}`)
  const beta = events.flatMap(event => event.type === "team-timeline" && "member" in event && event.member === "beta"
    ? [event.kind] : [])
  expect(beta).toEqual(["spawn-requested", "spawn-rejected", "spawn-failed", "slot-released"])
  await team.dispose()
})

it("clears the team when the host disposes its handle", async () => {
  const { team, events } = openScript({ lead: [task("alpha")] })
  await team.run("Go.")
  await team.dispose()
  expect(team.team.messages()).toHaveLength(2)
  expect(team.team.members().map(member => member.name)).toEqual(["lead"])
  expect(team.snapshot().members.map(({ name, attached }) => [name, attached])).toEqual([["lead", true], ["alpha", false]])
  await team.team.dispose()
  expect(events.at(-1)).toEqual({ type: "team-disposed", teamId: team.team.id })
  expect([team.team.messages(), team.team.members(), team.snapshot().members]).toEqual([[], [], []])
})

const settledRow = (events: readonly object[], name: string) => events.flatMap(event => {
  const { kind, member, status } = event as { kind?: string; member?: string; status?: string }
  return kind === "worker-settled" && member === name ? [status] : []
})

it("closes the workers of a run that somebody aborts", async () => {
  const working = gate()
  const never = gate()
  const { team, log, events } = openScript({
    lead: [task("alpha"), { after: never.passed }],
    alpha: [{ after: () => { working.open(); return never.passed() } }],
  })
  const controller = new AbortController()
  const run = team.run("Go.", { signal: controller.signal })
  await working.passed()
  await new Promise(resolve => setTimeout(resolve, 5))
  controller.abort(new Error("stop now"))
  await expect(run).rejects.toThrow("stop now")
  await team.whenQuiet()
  expect(settledRow(events, "alpha")).toEqual(["cancelled"])
  expect(team.workers()).toEqual([])
  const next = await team.run("Next.")
  expect(next.text).toBe("lead 3")
  expect(log.at(-1)).toContain("Next.")
  await team.dispose()
})

it("goes on with the report of a busy worker when a model call of the lead fails", async () => {
  const failed = gate()
  const { team, log } = openScript({
    lead: [task("alpha"), { fail: "model down" }], alpha: [{ after: failed.passed }],
  }, { team: { onEvent: (event: { kind?: string; member?: string }) => {
    if (event.kind === "member-settled" && event.member === "lead") failed.open()
  } } })
  const response = await team.run("Go.")
  expect(response.text).toBe("lead 3")
  expect(log.at(-1)).toContain("notice(alpha completed alpha 1)")
  await team.dispose()
})

it("offers the tasks of the board to an idle worker, one run for each offer", async () => {
  const create = (id: string) => ({ call: ["task_create", { id, title: `Do ${id}.` }] as const })
  const { team, log } = openScript({ lead: [task("alpha"), wait, create("t1"), wait] }, { collaboration: true })
  await team.run("Go.")
  await team.whenQuiet()
  const runs = of(log, "alpha")
  expect(runs).toHaveLength(2)
  expect(runs[1]).toContain("t1")
  await team.dispose()
})

it("limits the messages of a pair", async () => {
  const send = (message: string) => ({ call: ["send_input", { target: "alpha", message }] as const })
  const { team, log } = openScript({ lead: [task("alpha"), wait, send("One."), send("Two.")] },
    { collaboration: { maxPeerTurnsPerPair: 1 } })
  await team.run("Go.")
  const results = of(log, "lead").filter(line => line.includes(": = "))
  expect(results[3]).toMatch(/\[TOOL_FAILED\] .*peer turn/)
  expect(of(log, "alpha").join("\n")).toContain("One.")
  expect(of(log, "alpha").join("\n")).not.toContain("Two.")
  await team.dispose()
})
