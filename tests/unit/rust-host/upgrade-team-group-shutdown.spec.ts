import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { gate, openScript } from "./team-script-fixture"

const fixtures = dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json")
const path = join(fixtures, "team_group_shutdown.json")

async function exercise() {
  const entered = gate()
  const release = gate()
  const order: string[] = []
  const end = async () => {
    order.push("end")
    entered.open()
    await release.passed()
  }
  const { team, requests } = openScript({}, {
    workerSessionOptions: { lifecycleHooks: { SessionEnd: [{ handler: end }] } },
  })
  try {
    await team.run("hello")
    const controls = requests[0]?.tools?.map(tool => tool.name)
    for (const name of ["writer", "reader"]) {
      await team.spawn({ name, task: "work" })
      await team.awaitWorker(name)
    }
    await team.whenQuiet()
    team.team.detach("writer")
    const closing = team.dispose()
    await entered.passed()
    const quiet = team.whenQuiet().then(() => { order.push("quiet") })
    order.push("release")
    release.open()
    await Promise.all([closing, quiet])
    await team.whenQuiet()
    return { controls, order }
  } finally {
    release.open()
    await team.dispose()
  }
}

it("joins an ongoing close and ends only the retained workers", async () => {
  expect(await exercise()).toEqual(JSON.parse(readFileSync(path, "utf8")))
})
