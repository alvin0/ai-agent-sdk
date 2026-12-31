import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { createDefinedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { Script, answer, batch, call, fail } from "./upgrade-fixture"

function latch() {
  let open = () => {}
  const ready = new Promise<void>(resolve => { open = resolve })
  return { open, ready }
}

class Gated extends Script {
  readonly started = latch()
  readonly resume = latch()
  override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
    let first = this.requests.length === 0
    for await (const chunk of super.stream(request)) {
      if (first && chunk.type === "block-end") {
        first = false
        this.started.open()
        await this.resume.ready
      }
      yield chunk
    }
  }
}

function member(id: string, model: Script) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], model)
  const agent = defineAgent({ id, provider: "offline", model: "gpt-6-luna",
    mode: "basic", instructions: "read", compaction: false })
  return { agent, registry, sessionOptions: { conversationId: id + "-chat" } }
}

function command(name: string, args: object) {
  return batch(call(name, name, JSON.stringify(args)))
}

function setup(mode: string) {
  const target = "reader"
  const begin = call("first", "followup_task", JSON.stringify({ target, message: "begin" }))
  const start = mode === "wake" ? [batch(begin), answer()] : []
  const author = new Script([...start,
    command("followup_task", { target, message: "late mail" }), command("list_agents", {}), answer(),
    command("wait_agents", { targets: [target] }), command("get_agent_result", { target }), answer(),
  ])
  const first = mode === "covered" || mode === "failed" ? command("list_agents", {}) : answer("initial")
  const reader = new Gated([first, mode === "failed" ? fail(false, "INVALID_REQUEST", "failed") : answer("read")])
  const lead = member("author", author)
  const defined = createDefinedAgentTeam({ team: { id: "desk" },
    registry: lead.registry, members: [lead, member(target, reader)] })
  return { reader, author, defined }
}

function receipts(script: Script) {
  return script.requests.flatMap(request => toolReceipts(request))
}

function toolReceipts(request: GenerateOptions) {
  return request.messages.flatMap(({ content }) =>
    typeof content === "string" ? [] : content.flatMap(block =>
      block.type !== "tool-result" ? [] : block.content.flatMap(item =>
        item.type === "text" ? [item.text.replace(/"waitedMs": \d+/g, '"waitedMs": 0')] : [])))
}

async function exercise(mode: string) {
  const { reader, author, defined } = setup(mode)
  try {
    const direct = mode === "wake" ? undefined : defined.run("reader", "begin")
    if (!direct) await defined.run("author", "wake")
    await reader.started.ready
    const busy = await defined.run("reader", "collision").then(() => "accepted", (e: Error) => e.message)
    await defined.run("author", "send")
    const listing = receipts(author).at(-1)
    reader.resume.open()
    await direct
    await defined.team.whenIdle("reader")
    await defined.run("author", "fetch")
    const calls = reader.requests.map(r => JSON.stringify(r.messages).includes("late mail"))
    return { busy, calls, listing, results: receipts(author).slice(-2) }
  } finally {
    reader.resume.open()
    await defined.team.dispose()
  }
}

async function requested() {
  const { reader, defined } = setup("direct")
  try {
    const sent = defined.team.followup("author", "reader", "queued")
    const status = defined.team.members().find(m => m.name === "reader")?.status
    await sent
    return status
  } finally {
    reader.resume.open()
    await defined.team.dispose()
  }
}

async function sample() {
  return { requested: await requested(), direct: await exercise("direct"), wake: await exercise("wake"),
    covered: await exercise("covered"), failed: await exercise("failed") }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("keeps unanswered wakes and publishes the outcome of a direct run that read a followup", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_wakes.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
