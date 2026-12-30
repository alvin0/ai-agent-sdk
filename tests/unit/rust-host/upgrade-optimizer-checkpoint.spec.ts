import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import type { Message } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { createContextOptimizer } from "@alvin0/ai-agent-sdk-core/memory"
import { createMemorySpillStore } from "@alvin0/ai-agent-sdk-core/tools"
import { answer, batch, call, fixture } from "./upgrade-fixture"

const log = "a".repeat(1500)
const dump = defineTool({ name: "dump", description: "dump", parameters: { type: "object" }, execute: () => log })
const tick = defineTool({ name: "tick", description: "tick", parameters: { type: "object" }, execute: () => "ok" })

function state(messages: readonly Message[]) {
  return messages.flatMap(message => message.content.flatMap(block => {
    if (block.type !== "tool-result") return []
    return block.content.flatMap(child => child.type === "text" ? [child.text === log ? "raw" : child.text] : [])
  }))
}

async function observe(mode: string) {
  const effects: unknown[] = []
  const opt = createContextOptimizer({
    store: createMemorySpillStore(), fullRequests: 1, observationThresholdBytes: 600, summaryBytes: 300,
  })
  let step = 0
  const hooks = opt.wrapHooks({
    beforeStep({ messages }) {
      step++
      effects.push(["before", ...state(messages)])
      return step === 2 && mode === "edit" ? { kind: "proceed", messages: messages.slice(0, 1) } : { kind: "proceed" }
    },
    checkpoint(ctx) {
      if (ctx.kind !== "before-model-request") return
      effects.push(["checkpoint", ...state(ctx.request.messages ?? [])])
      if (step === 2 && mode === "fail") throw Error("store unavailable")
    },
  })
  const replies = [batch(call("a", "dump")), batch(call("b", "tick")), answer()]
  const { run, model } = await fixture({ def: { tools: [dump, tick], compaction: false }, session: { hooks }, replies })
  try {
    const response = await run()
    if (!("outcome" in response)) throw Error("expected agent response")
    const first = response.text
    const reason = response.outcome.reason
    const failure = reason.kind === "error" ? { failure: reason.failure } : {}
    if (mode === "fail") await run("again")
    const requests = model.requests.map(r => state(r.messages))
    return { mode, first, ...failure, requests, effects, metrics: opt.metrics() }
  } finally { opt.dispose() }
}

async function exercise() {
  return [await observe("fail"), await observe("edit")]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "checkpoint.json"), "utf8"))

it("optimizes application edits and counts only persisted checkpoints", async () => {
  expect(await exercise()).toEqual(expected)
})
