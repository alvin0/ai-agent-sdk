// Reference: public collaboration board of TypeScript 0.1.19.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { openScript } from "./team-script-fixture"

async function failure(operation: Promise<unknown>) {
  try { await operation } catch (error) {
    const { code, message } = error as Error & { code?: string }
    return { code: code ?? null, message }
  }
  throw new Error("Unexpected board mutation")
}

type TaskHook = { hookEventName: string; taskId: string; subject: string; description?: string }

async function exercise() {
  const hooks: unknown[] = []
  function handler({ hookEventName, taskId, subject, description }: TaskHook) {
    hooks.push([hookEventName, taskId, subject, description ?? null])
  }
  const { team } = openScript({}, { collaboration: { maxTasks: 2 }, lifecycleHooks: {
    TaskCreated: [{ handler }], TaskCompleted: [{ handler }],
  } })
  try {
    await team.spawn({ name: "bob", task: "start" })
    await team.awaitWorker("bob")
    const board = team.collaboration!.board
    const a = await board.create("lead", { id: "a", title: "Research", notes: "important" })
    const b = await board.create("lead", { id: "b", title: "Edit", blockedBy: ["a"] })
    const before = board.snapshot()
    const full = await failure(board.create("lead", { id: "c", title: "Extra" }))
    const claim = await board.update("lead", { id: "a", action: "claim", expectedRevision: 1 })
    const foreign = await failure(board.update("bob", { id: "a", action: "release", expectedRevision: 2 }))
    const stale = await failure(board.update("lead", { id: "a", action: "release", expectedRevision: 1 }))
    const complete = await board.update("lead", { id: "a", action: "complete", expectedRevision: 2, result: "ok" })
    const ready = board.list()
    const edits = await Promise.all([
      board.update("lead", { id: "a", action: "reopen", expectedRevision: 3 }),
      board.update("lead", { id: "a", action: "annotate", expectedRevision: 4, notes: "new" }),
      board.update("lead", { id: "a", action: "claim", expectedRevision: 5 }),
      board.update("lead", { id: "a", action: "release", expectedRevision: 6 }),
    ])
    expect(Object.isFrozen(ready)).toBe(true)
    expect(Object.isFrozen(before.tasks)).toBe(true)
    return { reference: "TypeScript 0.1.19", a, b, before, full,
       claim, foreign, stale, complete, ready, edits, hooks, after: board.snapshot() }
  } finally {
    await team.dispose()
  }
}

type CallDetails = TaskHook & {
  turn?: number
  step?: number
  agentType?: string
  runId?: string
  assignee?: string
}

async function managed(stop: boolean) {
  const hooks: unknown[] = []
  function handler(input: CallDetails) {
    const { hookEventName, taskId, subject, description, assignee, turn, step, runId } = input
    hooks.push([hookEventName, taskId, subject, description ?? null, assignee ?? null, turn, step, Boolean(runId)])
    return stop ? { continue: false, stopReason: "stop now" } : undefined
  }
  const { team, requests } = openScript({ lead: [
    ["task_create", { id: "a", title: "Research", notes: "read" }],
    ["task_update", { id: "a", action: "claim", expectedRevision: 1 }],
    ["task_update", { id: "a", action: "complete", expectedRevision: 2, result: "done" }],
  ] }, { collaboration: true, lifecycleHooks: {
    TaskCreated: [{ handler }], TaskCompleted: [{ handler }],
  } })
  try {
    const run = team.run("work")
    const result = stop ? await failure(run) : (await run).outcome.toolCalls
    return { result, hooks, requests: requests.length, snapshot: team.collaboration!.board.snapshot() }
  } finally { await team.dispose() }
}

async function vetoed() {
  const { team } = openScript({}, { collaboration: true, lifecycleHooks: {
    TaskCompleted: [{ handler: () => ({ decision: "block", reason: "review first" }) }],
  } })
  try {
    const board = team.collaboration!.board
    await board.create("lead", { id: "a", title: "Check" })
    await board.update("lead", { id: "a", action: "claim", expectedRevision: 1 })
    const blocked = await failure(board.update("lead", { id: "a", action: "complete", expectedRevision: 2 }))
    return { blocked, remaining: board.list() }
  } finally { await team.dispose() }
}

async function measured() {
  return { ...await exercise(), model: await managed(false), stopped: await managed(true), veto: await vetoed() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_board_api.json"), "utf8"))
it("keeps immutable task views and applies owner checks, revisions and hooks in queue order", async () => {
  expect(await measured()).toEqual(expected)
})
