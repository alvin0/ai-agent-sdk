import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { AgentTeam, type TeamSessionPort } from "@alvin0/ai-agent-sdk-core/agent"
import { gate } from "./team-script-fixture"

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json")

function external(id: string, log: string[]) {
  const entered = gate()
  const cancelled = gate()
  let unanswered = false
  let running = false
  let runs = 0
  const session: TeamSessionPort = {
    definition: { id }, conversationId: id + "-chat",
    get isRunning() { return running },
    inject(message) {
      log.push("inject " + message.source.kind)
      if (message.source.kind === "agent-message") unanswered = true
      return log.length
    },
    async whenIdle() { if (running) await cancelled.passed() },
    hasUnansweredInput() { return unanswered },
    async runPending(invocation) {
      const signal = invocation?.signal
      log.push("run")
      running = true
      if (++runs === 2) {
        signal?.addEventListener("abort", () => { log.push("aborted"); cancelled.open() }, { once: true })
        entered.open()
        await cancelled.passed()
      }
      unanswered = false
      running = false
      return { completed: true, text: "checked", reason: { kind: "stop" } }
    },
  }
  return { session, entered }
}

async function scenario() {
  const team = new AgentTeam({ id: "desk" })
  const log: string[] = []
  const worker = external("peer", log)
  try {
    team.attach(external("lead", log).session)
    team.attach(worker.session)
    await team.sendMessage({ from: "lead", target: "peer", message: "read" })
    await team.followup("lead", "peer", "check")
    await team.whenIdle("peer")
    log.push("idle")
    await team.followup("lead", "peer", "again")
    await worker.entered.passed()
    const busy = await Promise.resolve().then(() => team.detach("peer")).then(() => "", e => e.message)
    await team.dispose()
    return { log, busy, running: worker.session.isRunning }
  } finally {
    await team.dispose()
  }
}

it("delivers mail to host sessions and cancels a pending run on close", async () => {
  expect(await scenario()).toEqual(JSON.parse(readFileSync(join(directory, "team_foreign_session.json"), "utf8")))
})
