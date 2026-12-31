import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { fail, fixture, settle } from "./upgrade-fixture"

const events = ["SessionStart", "UserPromptSubmit", "Stop", "InstructionsLoaded", "SessionEnd",
  "PreModelSwitch", "PostModelSwitch", "StopFailure", "Notification"]

interface Entry {
  source?: string
  loadReason?: string
  reason?: string | { kind: string }
  error?: { code?: string, message: string }
  fromModel?: string
  toModel?: string
  conversationId?: string
  runId?: string
  turn?: number
  step?: number
}

function detail(e: Entry) {
  return [e.source, e.loadReason, typeof e.reason === "string" ? e.reason : e.reason?.kind,
    e.error?.code, e.error?.message, e.fromModel, e.toModel].filter(Boolean).join(":")
}

function change(kind: string) {
  if (kind === "deny") return { decision: "deny", reason: "veto" }
  if (kind === "block") return { decision: "block", reason: "keep" }
  return {}
}

function capture(kind: string, calls: unknown[]) {
  return Object.fromEntries(events.map(name => [name, [{ handler(e: Entry) {
    calls.push([name, detail(e), !!e.conversationId, !!e.runId, e.turn ?? null, e.step ?? null])
    if (name === "PreModelSwitch") return change(kind)
    if (kind === "end-error" && name === "SessionEnd") throw new Error("cleanup")
    if (kind === "refuse" && name === "UserPromptSubmit") return { continue: false, stopReason: "bye" }
    return {}
  } }]]))
}

async function outcome(action: () => unknown) {
  try {
    await action()
    return "ok"
  } catch (error) {
    return (error as Error).message
  }
}

async function statusOf(p: Parameters<typeof settle>[0]) {
  const result = await settle(p)
  if (result instanceof Error) return [result.report?.status, result.code, result.message]
  return result.report.status
}

async function scenario(kind: string) {
  const calls: unknown[] = []
  const replies = kind === "failure" ? [fail()] : []
  const f = await fixture({ replies, session: { lifecycleHooks: capture(kind, calls) } })
  const status = []
  if (kind !== "unused") status.push(await statusOf(f.run()))
  if (kind === "reset") await f.session.reset()
  if (["reset", "switch", "block", "deny", "failure"].includes(kind)) {
    const options = kind === "reset" ? {} : { model: { provider: "p", model: "second" } }
    status.push(await statusOf(f.run("next", options)))
    status.push(await statusOf(f.run()))
  }
  await f.session.close()
  await f.session.close()
  const closed = [await outcome(() => f.run("late")), await outcome(() => f.session.snapshot()),
    await outcome(() => f.session.reset())]
  return { kind, calls, status, closed }
}

async function messages(reject: boolean) {
  const lifecycleHooks = {
    SessionStart: [{ handler: () => ({ systemMessage: "starting" }) }],
    UserPromptSubmit: [{ handler: () => ({ systemMessage: "prompt", continue: !reject, stopReason: "hold" }) }],
    Stop: [{ handler: () => ({ systemMessage: "done" }) }],
    SessionEnd: [{ handler: () => ({ systemMessage: "ended" }) }],
  }
  const actual: unknown[] = []
  const f = await fixture({ session: { lifecycleHooks }, event: event => {
    if (event.type !== "hook-system-message") return
    const item = event as typeof event & Entry & { hookEventName: string, message: string }
    actual.push([item.hookEventName, item.message, !!item.conversationId, !!item.runId, item.turn ?? null,
      item.step ?? null])
  } })
  await settle(f.run())
  return actual
}

async function exercise() {
  const results = []
  for (const name of ["unused", "close", "reset", "switch", "block", "deny", "failure", "refuse", "end-error"]) {
    results.push(await scenario(name))
  }
  return { runs: results, messages: [await messages(false), await messages(true)] }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "lifecycle_end.json"), "utf8"))
it("ends each lifecycle once and retains the last accepted model", async () => {
  expect(await exercise()).toEqual(expected)
})

it("uses a new conversation for snapshots and hooks after reset", async () => {
  const ids: string[] = []
  const lifecycleHooks = { SessionStart: [{ handler(input: { conversationId: string }) {
    ids.push(input.conversationId)
  } }] }
  const f = await fixture({ session: { lifecycleHooks } })
  await f.run("first")
  const before = f.session.snapshot().conversationId
  await f.session.reset()
  await f.run("second")
  const after = f.session.snapshot().conversationId
  expect(before).toBeTruthy()
  expect(after).toBeTruthy()
  expect(after).not.toBe(before)
  expect(ids).toEqual([before, after])
})
