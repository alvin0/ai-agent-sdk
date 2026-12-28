import { expect, it } from "vitest"
import { gate, openScript } from "./team-script-fixture.ts"
import { listen } from "./upgrade-direct-fixture.ts"

it("renders every character of lead memory without an explicit limit", async () => {
  const { team } = openScript({})
  try {
    const memory = team.lead.memory
    const content = "ab".repeat(3000) + " last"
    memory.remember({ kind: "fact", id: "one", content })
    const rendered = memory.render()
    expect([rendered.length, rendered.includes(content), rendered.slice(-24)]).toMatchInlineSnapshot(`
      [
        6224,
        true,
        "bab last"
      </task-memory>",
      ]
    `)
  } finally { await team.dispose() }
})

it("keeps a closed worker visible with its settled state", async () => {
  const { team } = openScript({})
  try {
    const worker = await team.spawn({ name: "w", task: "work" })
    await team.awaitWorker("w")
    const closed = await team.closeWorker("w")
    const view = team.workers().map(w => [w.name, w.status, w.result?.text])
    const roster = team.team.members().map(m => [m.name, m.status])
    const retained = team.snapshot().members.map(m => [m.name, m.attached, m.status, m.activeRuns])
    expect([worker.status, closed, view, roster, retained]).toMatchInlineSnapshot(`
      [
        "running",
        "completed",
        [],
        [
          [
            "lead",
            "idle",
          ],
        ],
        [
          [
            "lead",
            true,
            "idle",
            0,
          ],
          [
            "w",
            false,
            "completed",
            0,
          ],
        ],
      ]
    `)
  } finally { await team.dispose() }
})

it("reports failure in a quiet round and permits the next run", async () => {
  const hold = gate()
  const { team, log } = openScript({ lead: [undefined, { fail: "quiet failure" }], w: [{ after: hold.passed }] })
  try {
    const first = team.lead.run("go")
    await team.spawn({ name: "w", task: "work" })
    await first
    const quiet = team.whenQuiet()
    hold.open()
    const error = await quiet.then(() => "ok", (e: Error) => e.message)
    const next = await team.run("next")
    expect([error, next.text, log.filter(line => line.startsWith("lead"))]).toMatchInlineSnapshot(`
      [
        "Lead synthesis failed: quiet failure",
        "lead 3",
        [
          "lead 1: go",
          "lead 2: from w: | notice(w completed w 1)",
          "lead 3: from w: | notice(w completed w 1) | next",
        ],
      ]
    `)
  } finally { hold.open(); await team.dispose() }
})

it("counts linked agents against maxMembers and releases the slot after unlink", async () => {
  const { team } = openScript({}, { team: { id: "linked", maxMembers: 2 } })
  try {
    const unlink = team.team.linkAgent({ name: "remote", transport: {
      agentId: "peer", protocol: "fixture", async send() { throw Error("unexpected message") },
    } })
    const spawn = () => team.spawn({ name: "w", task: "work" }).then(w => w.name, (e: Error) => e.message)
    const full = await spawn()
    unlink()
    expect([full, await spawn()]).toMatchInlineSnapshot(`
      [
        "A2A team 'linked' reached its 2-member limit",
        "w",
      ]
    `)
  } finally { await team.dispose() }
})

it("resets the lead conversation and ends each lifecycle once", async () => {
  const seen: string[] = []
  const lifecycleHooks = listen("SessionStart SessionEnd", (name, input) => {
    seen.push(name + " " + String(input.reason))
  })
  const { team } = openScript({}, { leadSessionOptions: { lifecycleHooks } })
  const { lead } = team
  await lead.run("before")
  const old = lead.conversationId
  lead.reset()
  const reset = [lead.history.entries().length, old === lead.conversationId]
  await lead.run("after")
  await team.dispose()
  expect([reset, seen]).toMatchInlineSnapshot(`
    [
      [
        0,
        false,
      ],
      [
        "SessionStart undefined",
        "SessionEnd reset",
        "SessionStart undefined",
        "SessionEnd close",
      ],
    ]
  `)
})
