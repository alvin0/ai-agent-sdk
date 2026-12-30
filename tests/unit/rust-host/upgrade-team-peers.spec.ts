import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import type { AgentTeamEvent, LinkedAgentSendInput } from "../../../packages/core/src/agent/index.ts"
import { gate, openScript } from "./team-script-fixture"

async function attempt(run: () => unknown) {
  try { return await run() } catch (error) { return (error as Error).message }
}

function send(mode: string, log: unknown[]) {
  return async (input: LinkedAgentSendInput) => {
    const { teamId, sender, senderAgentId, content, messageId } = input
    expect(messageId).not.toBe("")
    expect(content[0]).toEqual({ type: "text", text: "A2A message " + messageId + " from " + sender + ":" })
    log.push({ teamId, sender, senderAgentId, body: content.slice(1) })
    if (mode === "throw") throw Error("offline")
    if (mode === "message") return { kind: "message" as const, succeeded: true, text: "answer", contextId: "ctx" }
    const succeeded = mode === "task"
    return { kind: "task" as const, succeeded, text: succeeded ? "finished" : "failure",
      contextId: "ctx", taskId: "t", state: succeeded ? "completed" : "failed" }
  }
}

function observe(events: string[]) {
  return (event: AgentTeamEvent) => {
    switch (event.type) {
      case "member-linked": events.push(event.type + " " + event.member.name); break
      case "member-run-start": case "member-run-end": case "member-run-cancelled": case "member-run-error":
        events.push(event.type + " " + event.member); break
      case "message-accepted": events.push(event.type + " " + event.message.target); break
    }
  }
}

async function queue(kind: string) {
  const events: string[] = []
  const entered = gate()
  const release = gate()
  const follower = gate()
  const { team } = openScript({}, {
    team: { id: "linked", maxMessages: 2, onEvent: observe(events) },
  })
  const seen: string[] = []
  const signals: AbortSignal[] = []
  const transport = {
    agentId: "peer", protocol: "fixture",
    async send(input: LinkedAgentSendInput) {
      if (input.signal) signals.push(input.signal)
      const block = input.content.at(-1)
      if (block?.type === "text") seen.push(block.text)
      if (seen.length === 2) {
        expect(team.team.messages()).toHaveLength(0)
        if (kind === "slow") await follower.passed()
      }
      entered.open()
      await release.passed()
      input.signal?.throwIfAborted()
      return { kind: "message" as const, succeeded: true, text: "ok", contextId: "c" }
    },
  }
  const unlink = team.team.linkAgent({ name: "remote", transport })
  const controller = new AbortController()
  const post = (message: string) => team.team.sendMessage({
    from: "lead", target: "remote", message, delivery: "wakeup", signal: controller.signal,
  }).then(reply => reply.status, (error: { code?: string; message: string }) =>
    controller.signal.aborted ? "cancelled" : error.code ?? error.message)
  try {
    const first = post("first")
    await entered.passed()
    const second = post("second")
    const last = await post("third")
    const before = seen.slice()
    const refusal = kind === "unlink" ? await attempt(unlink) : null
    if (kind === "cancel") controller.abort()
    release.open()
    const reply = await first
    follower.open()
    const answers = [reply, await second, last]
    await team.whenQuiet()
    const aborted = signals.map(signal => signal.aborted)
    const retained = team.team.messages().length
    return { kind, refusal, before, seen, answers, aborted, retained, events }
  } finally { release.open(); follower.open(); await team.dispose() }
}

async function example(mode: string) {
  const events: string[] = []
  const { team } = openScript({}, { team: {
    id: "linked", maxMembers: 2, onEvent: observe(events), maxLinkedResultBytes: mode === "limit" ? 8 : 1024,
  } })
  const requests: unknown[] = []
  const transport = { protocol: "fixture", agentId: "peer", send: send(mode, requests) }
  const attach = (name: string) => team.team.linkAgent({ name, transport, description: "external" })
  try {
    const unlink = attach("remote")
    const errors = [await attempt(() => attach("remote")), await attempt(() => attach("other"))]
    const replies = []
    for (const delivery of ["quiet", "wakeup"] as const) {
      replies.push(await attempt(async () => {
        const { status, target, result } = await team.team.sendMessage({
          from: "lead", target: "remote", message: "work", delivery,
        })
        return { status, target, result }
      }))
    }
    const history = team.team.messages().map(({ targetAgentId, sender, delivery, result }) =>
      ({ targetAgentId, sender, delivery, result }))
    const peer = team.team.members().find(row => row.name === "remote")
    const view = { status: peer?.status, outcome: peer?.outcome ?? null }
    const bill = team.team.snapshot().members.find(row => row.name === "remote")
    const usage = bill?.usage ?? null
    unlink()
    const remove = attach("other")
    remove()
    return { mode, errors, requests, replies, history, view, usage, status: bill?.status ?? null, events }
  } finally { await team.dispose() }
}

async function deadline() {
  const events: string[] = []
  const { team } = openScript({}, { team: {
    id: "linked", operationTimeoutMs: 40, onEvent: observe(events),
  } })
  let cancelled = false
  try {
    team.team.linkAgent({ name: "remote", transport: {
      protocol: "fixture", agentId: "peer",
      async send(input: LinkedAgentSendInput): Promise<never> {
        return new Promise((_, reject) => {
          input.signal?.addEventListener("abort", () => {
            cancelled = true
            reject(input.signal?.reason)
          }, { once: true })
        })
      },
    } })
    const reason = await attempt(() => team.team.sendMessage({
      from: "lead", target: "remote", message: "deadline", delivery: "wakeup",
    }))
    await team.whenQuiet()
    return { reason, cancelled, events, retained: team.team.messages().length }
  } finally { await team.dispose() }
}

async function exercise() {
  const rows = []
  for (const mode of ["message", "task", "failed", "throw", "limit"]) rows.push(await example(mode))
  const queues = []
  for (const kind of ["serial", "unlink", "cancel", "slow"]) queues.push(await queue(kind))
  return { rows, deadline: await deadline(), queues }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_peers.json"), "utf8"))
it("links remote agents and records successful transport receipts independently of task failure", async () => {
  expect(await exercise()).toEqual(expected)
})
