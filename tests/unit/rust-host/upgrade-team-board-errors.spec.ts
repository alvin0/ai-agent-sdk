import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { openScript } from "./team-script-fixture"

async function blocked() {
  const { team } = openScript({}, { collaboration: true, lifecycleHooks: {
    TaskCreated: [{ handler: () => ({ decision: "block", reason: "review first" }) }],
  } })
  try {
    if (!team.collaboration) throw Error("missing board")
    await team.collaboration.board.create("lead", { id: "a", title: "review" })
  } catch (error) {
    if (!(error instanceof Error)) throw error
    const plain = Object.getPrototypeOf(error) === Error.prototype
    return { code: Reflect.get(error, "code"), text: String(error), plain }
  } finally { await team.dispose() }
  throw Error("expected blocked task")
}

async function sample() {
  const filters = [{ status: null }, { status: "unknown" }, { status: "" },
    {}, { status: "ready" }, { status: "pending" }]
  const lead = [...filters.map(input => ["task_list", input] as const), { text: "end" }]
  const { team, inputs } = openScript({ lead }, { collaboration: true })
  try {
    const answer = await team.run("organize")
    const board = team.collaboration?.board
    if (!board) throw new Error("missing board")
    let fault = ""
    try {
      await board.create("x", { id: "one", title: "one" })
    } catch (error) { fault = String(error) }
    return {
      script: filters.map(input => ["task_list", input]), kind: "filters",
      replies: inputs.filter(text => text.startsWith("= ")).map(text => text.slice(2)),
      text: answer.text, total: answer.outcome.toolCalls, fault, blocked: await blocked(),
    }
  } finally { await team.dispose() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("distinguishes an absent task filter from null and identifies an unknown collaboration member", async () => {
  const data = readFileSync(join(dirname(parity), "team_board_errors.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(data))
})
