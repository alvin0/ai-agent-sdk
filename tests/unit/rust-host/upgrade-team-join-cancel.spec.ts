import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { gate, openScript } from "./team-script-fixture"

const fixtures = dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json")
const path = join(fixtures, "team_join_cancel.json")

async function exercise() {
  const hold = gate(), entered = gate()
  const after = async () => {
    entered.open()
    await hold.passed()
  }
  const { team, log } = openScript({ lead: [{ after }] })
  try {
    team.steer("go")
    await entered.passed()
    const controller = new AbortController()
    const reason = new Error("caller left")
    const cancelled = () => team.whenQuiet(controller.signal)
      .then(() => "quiet", error => error === reason ? reason.message : String(error))
    const first = cancelled()
    let done = false
    const other = team.whenQuiet().then(() => { done = true })
    controller.abort(reason)
    const during = await first
    const before = await cancelled()
    const running = !done
    hold.open()
    await other
    return { during, before, running, log, status: team.team.members().map(m => m.status) }
  } finally {
    hold.open()
    await team.dispose()
  }
}

it("cancels only the calling join while the lead and another join continue", async () => {
  expect(await exercise()).toEqual(JSON.parse(readFileSync(path, "utf8")))
})
