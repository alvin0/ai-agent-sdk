// TypeScript 0.1.19. Exercise the point when settlement and an explicit model wait race.
import { setImmediate as tick, setTimeout as sleep } from "node:timers/promises"
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent } from "../../../packages/core/src/agent/index.ts"
import { gate, openScript, type Turn } from "./team-script-fixture"

function work(delay: number, name: string) {
  const text = name + " result"
  if (delay === 0) return [{ text }]
  return [{ text, after: () => delay === 1 ? tick() : sleep(delay) }]
}

function factory() {
  return {
    workerTemplate: undefined,
    async workerFactory({ name }: { name: string }) {
      return defineAgent({
        id: "member-" + name, provider: "offline", model: "gpt-6-luna", mode: "basic", compaction: false,
        instructions: "Private " + name,
      })
    },
    lifecycleHooks: { SubagentStart: [{ handler() {} }], SubagentStop: [{ handler() {} }] },
  }
}

async function play(count: number, delay: number, read: boolean, dynamic: boolean) {
  const targets = ["alpha", "beta", "gamma"].slice(0, count)
  const spawned: Turn = { calls: targets.map(name => ["spawn_agent", { name, task: "read " + name }]) }
  const ready = gate()
  const lead: Turn[] = [spawned]
  if (read) lead.push({ after: async () => { await ready.passed(); await tick() },
    call: ["get_agent_result", { target: "alpha" }] })
  lead.push({ call: ["wait_agents", { targets }] }, { text: "done" })
  const log: string[] = []
  const finished = new Set<string>()
  const ids = count === 1 ? { workerSessionOptions: { conversationId: "chat-alpha" } } : {
    workerSessionOptionsFactory: ({ name }: { name: string }) => ({ conversationId: "chat-" + name }),
  }
  const { team, inputs } = openScript({ lead, ...Object.fromEntries(targets.map(name => [name, work(delay, name)])) }, {
    ...ids, ...dynamic ? factory() : {}, modelToolSurface: "lean", maxWorkers: 3, autoLeadCoordination: false,
    ...read ? { onWorkerEvent: (name: string, e: { type: string }) => {
      if (e.type === "agent-end") finished.add(name)
      if (finished.size === count) ready.open()
    } } : {},
  })
  try {
    const reply = await team.run("work", { onEvent(e) {
      if (e.type !== "tool-result") return
      for (const b of e.result.content) if (b.type === "text") log.push(b.text)
    } })
    const notices = inputs.filter(line => line.startsWith("Managed worker settlement"))
    return { count, delay, read, dynamic, log, notices, text: reply.text }
  } finally { await team.dispose(); await team.team.dispose() }
}

async function sample() {
  const rows = []
  for (const count of [1, 3]) {
    for (const delay of [0, 1, 20]) {
      for (const dynamic of [true, false]) {
        rows.push(await play(count, delay, false, dynamic), await play(count, delay, true, dynamic))
      }
    }
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("collects each unread worker exactly once on an explicit lean wait", async () => {
  expect(await sample()).toEqual(JSON.parse(readFileSync(join(dirname(parity), "team_lean_results.json"), "utf8")))
})
