import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { gate } from "./team-script-fixture"
import { answer, batch, fail, fixture, Script } from "./upgrade-fixture"

const past = "context to keep ".repeat(500)
const inserted = "please verify"
const PreCompact = ["first point", "", "second point"].map(customInstructions => ({
  handler: () => ({ customInstructions }),
}))

async function summary(auto: boolean, runtime: boolean, broken = false) {
  const compaction = { auto, maxInputTokens: 500, retainTokens: 10, compactionRetries: 0,
    summarizationProvider: "p", summarizationModel: "summary" }
  const f = await fixture({ runtime, def: { compaction, tools: [] }, session: { lifecycleHooks: { PreCompact } },
    replies: [broken ? fail(false, "BAD", "broken") : answer("checkpoint"), answer("done")], slow: true })
  f.session.inject(past)
  if (!auto) f.session.inject("last request")
  const receipts: (string | number)[] = []
  f.model.beforeChunk = chunk => {
    if (chunk.type !== (broken ? "finish" : "text-delta") || f.model.requests.length !== 1) return
    for (const text of [inserted, "also check"]) {
      try { receipts.push(f.session.inject(text)) } catch (e) { receipts.push((e as Error).message) }
    }
  }
  if (auto) await f.run("last request")
  else {
    await f.session.compact()
    await f.session.runPending()
  }
  const [first, ...work] = f.model.requests
  const tail = first?.messages.flatMap(m => m.content.flatMap(b => b.type === "text" ? [b.text] : []))
    .find(text => text.includes("first point"))?.split("first point").at(-1)
  const messages = work.map(req => req.messages.flatMap(m => m.content.flatMap(b => b.type === "text" &&
    ["last request", inserted, "also check"].includes(b.text) ? [b.text] : [])))
  return { receipts, tail, messages }
}

async function refused() {
  const compaction = { auto: false, maxInputTokens: 500, retainTokens: 10, compactionRetries: 0,
    summarizationProvider: "p", summarizationModel: "summary" }
  const f = await fixture({ runtime: true, def: { compaction, tools: [] },
    session: { usagePolicy: { onMissing: "fail" } }, slow: true,
    replies: [answer("checkpoint").filter(chunk => chunk.type !== "usage"), answer("done")] })
  f.session.inject(past)
  f.session.inject("last request")
  let receipt: number | string = "missing"
  f.model.beforeChunk = chunk => {
    if (chunk.type !== "text-delta" || f.model.requests.length !== 1) return
    try { receipt = f.session.inject(inserted) } catch (e) { receipt = (e as Error).message }
  }
  const failure = await f.session.compact().then(() => null, (e: Error) => e.message)
  await f.session.runPending()
  const messages = JSON.stringify(f.model.requests.at(-1)?.messages)
  return { receipt, failure, kept: messages.includes(past), delivered: messages.includes(inserted) }
}

async function overflow() {
  const compaction = { auto: true, maxInputTokens: 100000, retainTokens: 10,
    summarizationProvider: "p", summarizationModel: "summary" }
  const f = await fixture({ def: { compaction, tools: [] },
    replies: [fail(false, "CONTEXT_WINDOW_EXCEEDED", "full"), answer("brief"), answer("done")], slow: true })
  f.session.inject(past)
  let receipt: number | string = "missing"
  f.model.beforeChunk = chunk => {
    if (chunk.type !== "text-delta" || f.model.requests.length !== 2) return
    try { receipt = f.session.inject(inserted) } catch (e) { receipt = (e as Error).message }
  }
  await f.run("last request")
  const visibility = f.model.requests.map(req => JSON.stringify(req.messages).includes(inserted))
  return { receipt, visibility }
}

async function checkpoint(runtime: boolean) {
  const seen: string[] = []
  const hooks = { checkpoint({ kind, logger }: { kind: string; logger?: { info: unknown } }) {
    seen.push(kind + ":" + typeof logger?.info)
  } }
  const f = await fixture({ runtime, replies: [batch(), answer()], session: { hooks } })
  await f.run()
  return seen
}

async function workerMail() {
  const writing = gate(), release = gate()
  class Summary extends Script {
    override async *stream(_options: GenerateOptions): AsyncGenerator<StreamChunk> {
      writing.open()
      await release.passed()
      yield* answer("brief")
    }
  }
  const primary = new Script([answer(past.repeat(3)), answer("done")])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], primary)
  registry.registerAdapter(["summary"], new Summary([]))
  const agent = (id: string) => defineAgent({ id, instructions: "Work.", provider: "p", model: "gpt-6-luna",
    contextWindow: 5000,
    compaction: { retainTokens: 20, summarizationProvider: "summary", summarizationModel: "abridge" } })
  const team = createManagedAgentTeam({ registry, lead: agent("lead"), workerTemplate: agent("worker"),
    delegationMode: "proactive", progressiveToolDisclosure: false })
  try {
    await team.spawn({ name: "alpha", task: "read", context: "fresh" })
    await team.awaitWorker("alpha")
    const send = (message: string) =>
      team.team.sendMessage({ from: "lead", target: "alpha", message, delivery: "wakeup" })
    await send("again")
    await writing.passed()
    const receipt = await send(inserted).then(() => "sent", (e: Error) => e.message)
    release.open()
    await team.team.whenIdle("alpha")
    return { receipt, prompts: primary.requests.map(req => JSON.stringify(req.messages).includes(inserted)) }
  } finally {
    release.open()
    await team.dispose()
  }
}

async function sample() {
  return {
    auto: await summary(true, false), manual: await summary(false, false),
    runtime: await summary(true, true), manualRuntime: await summary(false, true),
    broken: await summary(true, false, true), overflow: await overflow(), refused: await refused(),
    plainLog: await checkpoint(false), runtimeLog: await checkpoint(true), worker: await workerMail(),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("preserves input sent during a summary and supplies compact instructions and checkpoint loggers", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "maintenance_mail.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
