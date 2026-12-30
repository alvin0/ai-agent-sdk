import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  createApprovalBroker, createApprovalRequest, fixedApprovalBroker, withApprovalPersistence,
  type ApprovalRequest, type ApprovalDecision,
} from "@alvin0/ai-agent-sdk-core/agent"
import { ToolCallId } from "@alvin0/ai-agent-sdk-core"
import { batch, call, fixture, tool } from "./upgrade-fixture"

function listener(kind: string, log: unknown[]) {
  const broker = createApprovalBroker({ maxPending: 1 })
  broker.onRequest(r => {
    const id = r.approvalRequestId
    log.push(["issue", r.callId, r.providerCallId, r.toolName, r.args, r.reason, r.turn, r.step,
      Boolean(r.runId), Boolean(r.conversationId), id !== r.callId, broker.pending().length])
    if (kind === "run") broker.abortRun(String(r.runId))
    if (kind === "session") broker.abortSession(String(r.conversationId))
    if (kind === "all") broker.abortAll()
    if (kind === "allow" || kind === "deny" || kind === "error-decision") {
      log.push(["answer", broker.resolve(id, kind === "deny" ? "deny" : "allow"), broker.resolve(id, "deny")])
    }
  })
  return broker
}

function store(kind: string, log: unknown[]) {
  return {
    async savePending(request: ApprovalRequest) {
      log.push(["pending", request.toolName, request.reason])
      if (kind === "error-pending") throw Error("pending failed")
    },
    async saveDecision(request: ApprovalRequest, decision: ApprovalDecision) {
      log.push(["saved", request.callId, decision])
      if (kind === "error-decision") throw Error("decision failed")
    },
  }
}

async function run(kind: string) {
  const log: unknown[] = []
  const broker = listener(kind, log)
  const inner = kind === "fixed" ? fixedApprovalBroker("allow") : broker
  const approvals = withApprovalPersistence(inner, store(kind, log))
  const interceptor = { name: "check", async before() { return { kind: "ask", reason: "access" } } }
  const f = await fixture({
    def: { tools: [tool(() => { log.push(["ran"]); return 7 })] },
    session: { approvals, interceptors: [interceptor] },
    replies: [batch(call("c", "t", '{"n":1}'))],
  })
  let outcome: unknown
  try {
    outcome = (await f.run()).text
  } catch (error) {
    const e = error as Error & { code?: string }
    outcome = [e.code ?? null, e.message]
  }
  const results = f.model.requests.flatMap(request => request.messages.flatMap(message => message.content
    .flatMap(block => block.type === "tool-result" ? [block] : [])))
  return { kind, log, outcome, results, pending: broker.pending().length }
}

function invalidLimit() {
  try {
    createApprovalBroker({ maxPending: 0 })
    return null
  } catch (error) {
    return (error as Error).message
  }
}

async function standalone() {
  const next = () => createApprovalRequest({
    callId: ToolCallId("same"), toolName: "edit", args: { id: 2 }, turn: 3, step: 4, reason: "check",
  })
  const broker = createApprovalBroker({ maxPending: 1 })
  const first = next()
  const other = next()
  const answer = broker.request(first)
  const replay = await broker.request(other).catch((e: Error) => e.message)
  const cancelled = await broker.request(next(), AbortSignal.abort())
  const pending = broker.pending().map(item => [item.providerCallId, item.toolName, item.args, item.turn, item.step])
  const wrong = broker.resolve(first.callId, "deny")
  const accepted = broker.resolve(first.approvalRequestId, "allow")
  const again = broker.resolve(first.approvalRequestId, "deny")
  const fixed = await fixedApprovalBroker("deny").request(next())
  const controller = new AbortController()
  const waiting = next()
  const withdrawn = broker.request(waiting, controller.signal)
  controller.abort()
  const remaining = broker.pending().length
  const late = broker.resolve(waiting.approvalRequestId, "allow")
  const fresh = next()
  const admitted = broker.request(fresh)
  broker.resolve(fresh.approvalRequestId, "deny")
  return { kind: "direct", invalidLimit: invalidLimit(),
    withdrawn: await withdrawn, late, admitted: await admitted, pending,
    distinct: first.approvalRequestId !== other.approvalRequestId,
    replay, cancelled, wrong, accepted, again, answer: await answer, fixed, remaining }
}

async function exercise() {
  const rows = []
  for (const kind of ["allow", "deny", "fixed", "run", "session", "all", "error-pending", "error-decision"]) {
    rows.push(await run(kind))
  }
  return [...rows, await standalone()]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "approval_journal.json"), "utf8"))
it("publishes requests before saving and journals even immediate answers exactly once", async () => {
  expect(await exercise()).toEqual(expected)
})
