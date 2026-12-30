import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import type { Message } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { createContextOptimizer } from "@alvin0/ai-agent-sdk-core/memory"
import { createMemorySpillStore, diagnosticLineNumbers } from "@alvin0/ai-agent-sdk-core/tools"
import { answer, batch, call, fixture } from "./upgrade-fixture"

const log = "build 🌏\n".repeat(240) + "FAIL demo.ts:3\nline missing\nexit 1"
const dump = defineTool({ name: "dump", description: "dump", parameters: { type: "object" }, execute: () => log })
const wait = defineTool({ name: "tick", description: "tick", parameters: { type: "object" }, execute: () => "ok" })

function toolResults(messages: readonly Message[]) {
  return messages.flatMap(m => m.content.flatMap(block => {
    if (block.type !== "tool-result") return []
    return block.content.flatMap(child => child.type === "text" ? [child.text === log ? "raw" : child.text] : [])
  }))
}

function create(mode: string, effects: unknown[]) {
  const store = createMemorySpillStore()
  return createContextOptimizer({
    store, fullRequests: 2, observationThresholdBytes: 600, summaryBytes: 300, reductionThresholdBytes: 500,
    log(name, text) {
      effects.push(["log", name, text === log])
      return mode === "preview" ? undefined : { status: "fail", requiredLines: [1] }
    },
    reducer: { async reduce(input) {
      effects.push(["reduce", input.status, input.requiredLines, input.signal.aborted, input.text === log])
      const source = input.text.split("\n")
      const ids = [1, ...diagnosticLineNumbers(input.text)]
      return { status: mode === "wrong" ? "pass" : input.status,
        lines: ids.map(line => ({ line, text: source[line - 1] ?? "" })) }
    } },
  })
}

async function observe(mode: string) {
  const effects: unknown[] = []
  const optimizer = create(mode, effects)
  const hooks = optimizer.wrapHooks({
    beforeStep(ctx) { effects.push(["before", ...toolResults(ctx.messages)]); return { kind: "proceed" } },
    checkpoint(ctx) {
      if (ctx.kind === "before-model-request") effects.push(["checkpoint", ...toolResults(ctx.request.messages ?? [])])
    },
  })
  const read = call("d", optimizer.retrievalTool.name, JSON.stringify({ locator: "spill:dump:1", offset: 6, limit: 4 }))
  const replies = [batch(call("a", "dump")), batch(call("b", "tick")), batch(call("c", "tick")),
    batch(read), answer()]
  const { session, model, run } = await fixture({
    def: { tools: [dump, wait, optimizer.retrievalTool], compaction: false }, session: { hooks }, replies,
  })
  if (!("history" in session)) throw Error("local")
  try {
    const reply = await run()
    return { mode, effects, requests: model.requests.map(r => toolResults(r.messages)),
      raw: toolResults(session.history.messages()), metrics: optimizer.metrics(), text: reply.text }
  } finally { optimizer.dispose() }
}

async function exercise() {
  const rows = []
  for (const mode of ["preview", "verified", "wrong"]) rows.push(await observe(mode))
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "observations.json"), "utf8"))

it("projects after successful checkpoints and retains raw receipts for retrieval", async () => {
  expect(await exercise()).toEqual(expected)
})
