import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { openScript } from "./team-script-fixture.ts"

async function mailbox(kind: string) {
  const retained = kind === "evict" ? 2 : 10
  const { team } = openScript({ alpha: [{ text: "checked" }] }, {
    team: {
      maxMessages: kind === "reject" ? 3 : retained,
      maxMailboxBytes: kind === "small" ? 300 : 65536,
      maxMessageBytes: kind === "bytes" ? 256 : 65536,
      mailboxOverflow: kind === "reject" ? "reject" : "evict-oldest",
    },
  })
  const answers = []
  try {
    await team.spawn({ name: "alpha", task: "Review" })
    await team.awaitWorker("alpha")
    await team.whenQuiet()
    const parts = [{ type: "text", text: "part one" }, { type: "text", text: "part two" }] as const
    for (const message of ["hi", "📮".repeat(65), "bye", parts]) {
      try {
        const sent = await team.team.sendMessage({ from: "lead", target: "alpha", message, delivery: "quiet" })
        expect(team.team.messages().at(-1)?.id).toBe(sent.messageId)
        answers.push([sent.target, sent.status, sent.delivery])
      } catch (error) {
        answers.push((error as Error).message)
      }
    }
    const history = team.team.messages().map(item => ({
      from: item.sender, to: item.target, delivery: item.delivery, status: item.status,
      text: item.content.map(block => block.type === "text"
        ? block.text.replace(/^A2A message [0-9a-f-]{36} from /, "A2A message <id> from ") : block.type),
    }))
    return { kind, answers, history }
  } finally { await team.dispose() }
}

async function wake() {
  const { team, log, inputs } = openScript({ alpha: [{ text: "ready" }, { text: "read" }] })
  try {
    await team.spawn({ name: "alpha", task: "Review" })
    await team.awaitWorker("alpha")
    await team.whenQuiet()
    await team.team.sendMessage({ from: "lead", target: "alpha", message: "hold this", delivery: "quiet" })
    await team.whenQuiet()
    const before = log.length
    team.team.wake("alpha", "host")
    await team.whenQuiet()
    return { kind: "wake", before, after: log.length, delivered: inputs.filter(text => text === "hold this") }
  } finally { await team.dispose() }
}

async function exercise() {
  const rows = []
  for (const kind of ["normal", "evict", "reject", "bytes", "small"]) rows.push(await mailbox(kind))
  return [...rows, await wake()]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_mailbox.json"), "utf8"))
it("reads retained messages after eviction, rejection and UTF-8 size checks", async () => {
  expect(await exercise()).toEqual(expected)
})
