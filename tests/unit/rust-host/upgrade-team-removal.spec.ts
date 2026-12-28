import { expect, it } from "vitest"
import { sleep } from "./upgrade-fixture"
import { gate, openScript, told } from "./team-script-fixture"

async function remove(mode: string, hook: string) {
  const log: string[] = []
  const lifecycleHooks = { SessionEnd: [{ async handler() {
    log.push("end")
    if (hook === "throw") throw Error("cannot write")
    if (hook === "slow") await sleep(8)
    log.push("returned")
  } }] }
  const { team } = openScript({}, { maxRetainedWorkers: 1, progressUpdates: false,
    workerSessionOptions: hook === "none" ? {} : { lifecycleHooks } })
  team.team.subscribe(event => {
    if (event.type === "team-timeline" && event.kind === "member-closed") log.push("closed")
  })
  try {
    await team.spawn({ name: "w1", task: "first" })
    await team.whenQuiet()
    if (mode === "evict") {
      await team.spawn({ name: "w2", task: "second" })
      await team.whenQuiet()
    } else if (mode === "close") await team.closeWorker("w1")
    else if (mode === "detach") team.team.detach("w1")
    else team.removeWorker("w1")
    await sleep(20)
    return [log.slice(), team.team.members().map(m => m.name), team.workers().map(w => w.name)]
  } finally { await team.dispose() }
}

async function evictions() {
  const rows = []
  for (const hook of ["none", "normal", "slow", "throw"]) rows.push(await remove("evict", hook))
  return rows
}

it("evicts completed members with synchronous and asynchronous cleanup", async () => {
  const rows = await evictions()
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        [
          "closed",
        ],
        [
          "lead",
          "w2",
        ],
        [
          "w2",
        ],
      ],
      [
        [
          "closed",
          "end",
          "returned",
        ],
        [
          "lead",
          "w2",
        ],
        [
          "w2",
        ],
      ],
      [
        [
          "closed",
          "end",
          "returned",
        ],
        [
          "lead",
          "w2",
        ],
        [
          "w2",
        ],
      ],
      [
        [
          "closed",
          "end",
        ],
        [
          "lead",
          "w2",
        ],
        [
          "w2",
        ],
      ],
    ]
  `)
})

it("distinguishes removal from detaching an address", async () => {
  expect([await remove("remove", "normal"), await remove("close", "slow"), await remove("detach", "none")])
    .toMatchInlineSnapshot(`
      [
        [
          [
            "closed",
            "end",
            "returned",
          ],
          [
            "lead",
          ],
          [],
        ],
        [
          [
            "closed",
            "end",
            "returned",
          ],
          [
            "lead",
          ],
          [],
        ],
        [
          [
            "closed",
          ],
          [
            "lead",
          ],
          [
            "w1",
          ],
        ],
      ]
    `)
})

it("settles a running worker only once during disposal", async () => {
  const entered = gate()
  const { team, events } = openScript({ w: [{ after() {
    entered.open()
    return new Promise<void>(() => {})
  } }] }, { progressUpdates: false })
  await team.spawn({ name: "w", task: "work" })
  await entered.passed()
  await team.dispose()
  expect(told(events, "member-settled", "worker-settled", "member-closed")).toMatchInlineSnapshot(`
    [
      "member-settled w",
      "worker-settled w",
      "member-closed w",
    ]
  `)
})
