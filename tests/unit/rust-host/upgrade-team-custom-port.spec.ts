import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage, defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { defineTool, type TeamPort, type TeamSessionPort, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, Script } from "./upgrade-fixture"

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json")
const tools = ["first", "second"]

function control() {
  const sessions: TeamSessionPort[] = []
  const calls: string[] = []
  const attached: unknown[] = []
  const filtered: unknown[] = []
  const observed: unknown[] = []
  const catalog = new ToolRegistry()
  const definitions = tools.map(name => defineTool({
    name, description: name, parameters: { type: "object" },
    execute() { calls.push(name); return "sent" },
  }))
  for (const tool of definitions) catalog.register(tool)
  const team: TeamPort = {
    toolsFor(name, access) {
      attached.push([name, access])
      return definitions
    },
    attach(session, options) {
      sessions.push(session)
      attached.push([session.definition.id, session.conversationId, options?.name, options?.role])
    },
    instructionsFor(name) { return "Work with " + name + "." },
    observeInvocation(sender, signal) {
      observed.push([sender, signal.aborted])
      throw new Error("observer isolated")
    },
    filterCatalog(sender, available) {
      filtered.push([sender, available.names(), calls.length])
      return catalog.view({ allow: [calls.length ? "second" : "first"] })
    },
  }
  return { team, sessions, calls, attached, observed, filtered }
}

async function start(restored: boolean) {
  const model = new Script([
    batch(call("a", "first")), batch(call("b", "second")), answer(), batch(call("c", "second")), answer(),
  ])
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], model)
  const port = control()
  const agent = defineAgent({ id: "author", provider: "offline", model: "gpt-6-luna",
    instructions: "Answer.", compaction: false, mode: "basic" })
  const team = { team: port.team, role: "peer", tools: "reporting", name: "reader" } as const
  const session = agent.createSession({ registry, conversationId: "read-chat", ...restored ? {} : { team } })
  if (!restored) return { port, model, session }
  const snapshot = session.snapshot()
  await session.close()
  return { port, model, session: agent.resumeSession({ registry, snapshot, team }) }
}

async function custom(restored: boolean) {
  const { port, model, session } = await start(restored)
  const [peer] = port.sessions
  if (!peer) throw new Error("missing session")
  const count = peer.inject(createUserMessage({
    source: { kind: "app", producer: "mail" }, content: [{ type: "text", text: "review" }],
  }))
  const pending = peer.hasUnansweredInput?.()
  const run = peer.runPending()
  const running = peer.isRunning
  await peer.whenIdle()
  await run
  const state = [count, pending, running, peer.isRunning, peer.hasUnansweredInput?.(), peer.lastOutcome?.()?.completed]
  await session.run("continue")
  const requests = model.requests.map(r => [r.tools?.map(t => t.name), r.system?.includes("Work with reader.")])
  await session.close()
  return { attached: port.attached, filtered: port.filtered, observed: port.observed,
    state, requests, calls: port.calls }
}

it("attaches a session, isolates the invocation observer and projects the live team catalog", async () => {
  const expected = JSON.parse(readFileSync(join(root, "team_custom_port.json"), "utf8"))
  expect(await custom(false)).toEqual(expected)
  expect(await custom(true)).toEqual(expected)
})
