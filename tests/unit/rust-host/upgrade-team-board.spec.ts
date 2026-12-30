import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { openScript, type Turn } from "./team-script-fixture.ts"

const create = (id: string, blockedBy: string[] = []): Turn =>
  ({ call: ["task_create", { id, title: "Review " + id, notes: "initial", blockedBy }] })
const update = (action: string, expectedRevision: number, extra = {}): Turn =>
  ({ call: ["task_update", { id: "a", action, expectedRevision, ...extra }] })
const list: Turn = { call: ["task_list", { ids: ["a", "b"] }] }

const requests = {
  dependency: [create("a"), create("b", ["a"]), list, update("claim", 1),
    update("complete", 2, { result: "verified" }), list],
  stale: [create("a"), update("annotate", 1, { notes: "changed" }), update("claim", 1), list],
  release: [create("a"), update("claim", 1), update("release", 2), list],
  reopen: [create("a"), update("claim", 1), update("complete", 2), update("reopen", 3), list],
  duplicate: [create("a"), create("a"), list],
  unknown: [create("b", ["a"]), list],
  capacity: [create("a"), create("b"), list],
  bytes: [create("a"), list],
}

async function exercise() {
  const rows = []
  for (const [kind, lead] of Object.entries(requests)) {
    const collaboration = { maxTasks: kind === "capacity" ? 1 : 10, maxTaskBytes: kind === "bytes" ? 16 : 1024 }
    const { team, inputs } = openScript({ lead: [...lead, { text: "end" }] }, { collaboration })
    try {
      const { text, outcome } = await team.run("organize")
      const replies = inputs.filter(value => value.startsWith("= ")).map(value => value.slice(2))
      expect(replies).toHaveLength(lead.length)
      rows.push({ kind, script: lead.map(step => step.call), replies, text, total: outcome.toolCalls })
    } finally { await team.dispose() }
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_board.json"), "utf8"))
it("applies team task revisions, claims, dependencies and size limits", async () => {
  expect(await exercise()).toEqual(expected)
})
