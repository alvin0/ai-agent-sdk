// The messageBoard option postdates 0.1.19. Recorded on this branch’s native package (223ad99f).
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ToolCallId } from "../../../packages/core/src/index.ts"
import { teamJournal, type Fault } from "./team-journal-fixture"
import { openScript } from "./team-script-fixture"

const channels = [
  { name: "private", read: ["/root"] },
  { name: "dev", post: ["/root"], reply: ["/root/bob"] },
]

function teams(fault?: Fault) {
  const journal = teamJournal(fault)
  function open(id = "red", requirement: "required" | "best-effort" = "required") {
    const { team, requests } = openScript({}, {
      team: { id }, messageBoard: { channels, binding: journal.binding(requirement) },
    })
    function actor(member: string) {
      return async (op: string, args: unknown = {}) => {
        const tool = team.team.toolsFor(member).find(t => t.name === op)
        if (!tool) throw new Error("Missing board tool " + op)
        return await tool.execute(tool.parse?.(args) ?? args, {
          callId: ToolCallId("board"), toolName: op, turn: 1, step: 1, signal: new AbortController().signal,
          concludeTurn() {}, addContext() {},
        })
      }
    }
    async function add() {
      await team.spawn({ name: "bob", task: "review" })
      await team.awaitWorker("bob")
    }
    function notices() {
      return team.team.messages().filter(m => JSON.stringify(m.content).includes("Use read_post"))
        .map(({ sender, target, delivery }) => [sender, target, delivery])
    }
    async function close() { await team.dispose(); await team.team.dispose() }
    return { add, requests, close, lead: actor("lead"), bob: actor("bob"), notices }
  }
  return { ...journal, open }
}

async function outcome(operation: Promise<unknown>) {
  try {
    return await operation
  } catch (error) {
    const { code, message } = error as Error & { code?: string }
    return { code: code ?? null, message }
  }
}

const body = { channel: "dev", request_id: "x", text: "first 📝 post" }
const next = { ...body, request_id: "y", text: "next" }

async function reopen(team: ReturnType<ReturnType<typeof teams>["open"]>) {
  try {
    const page = await team.lead("read_post", { post_id: "p2", offset: 6, limit: 2 })
    if (!page || typeof page !== "object" || Array.isArray(page) || !("at" in page)) throw new Error("missing page")
    const { at, ...text } = page
    expect(typeof at).toBe("string")
    const replies = await team.lead("list_posts", { channel: "dev", thread_id: "p2" })
    const old = await team.lead("post", body)
    return { text, replies, old }
  } finally { await team.close() }
}

async function exercise() {
  const { open, calls } = teams()
  const first = open(), stale = open(), other = open("blue")
  const { lead, bob, notices } = first
  try {
    await stale.lead("list_channels")
    await first.add()
    const before = first.requests.length
    const channels = await bob("list_channels")
    const hidden = await lead("post", { ...body, request_id: "h", channel: "private", mentions: ["/root/bob"] })
    const denied = [await outcome(bob("read_post", { post_id: "p1" })), await outcome(bob("post", body))]
    const watch = await bob("subscribe", { channel: "dev", request_id: "s", subscribed: true })
    const root = await lead("post", body)
    const replay = await lead("post", body)
    const collision = await outcome(lead("append", body))
    const silent = await lead("append", next)
    const reply = await bob("post", { ...body, thread_id: "p2", text: "reply" })
    const page = await lead("list_posts", { channel: "dev", limit: 1 })
    const conflict = await outcome(stale.lead("post", next))
    const isolated = await other.lead("post", next)
    const wake = first.requests.length - before
    const mail = notices()
    await first.close()
    const restored = await reopen(open())
    return { calls, channels, hidden, denied, watch, root, replay, collision, silent, reply, page, conflict,
      isolated, wake, mail, ...restored }
  } finally { await first.close(); await stale.close(); await other.close() }
}

async function interrupted(fault: "hang-load" | "hang-save") {
  const { open, entered, aborted, calls } = teams(fault)
  const { close, lead } = open()
  const pending = outcome(lead("post", body))
  await entered.passed()
  await close()
  return { fault, calls, result: await pending, aborted: aborted() }
}

async function failure(fault: Fault, requirement: "required" | "best-effort") {
  const { open, calls } = teams(fault)
  const { close, lead, notices } = open("red", requirement)
  try {
    const results = [await outcome(lead("post", body)), await outcome(lead("post", next))]
    return { fault, requirement, calls, results, mail: notices() }
  } finally { await close() }
}

async function sample() {
  const errors = []
  for (const fault of ["load", "save", "stale"] as const) {
    errors.push(await failure(fault, "required"), await failure(fault, "best-effort"))
  }
  return { reference: "native TypeScript (shared message board since 223ad99f)", errors, board: await exercise(),
    close: [await interrupted("hang-load"), await interrupted("hang-save")] }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("binds durable channels to each team and delivers previews after commit only", async () => {
  expect(await sample()).toEqual(JSON.parse(readFileSync(join(dirname(parity), "team_channels.json"), "utf8")))
})
