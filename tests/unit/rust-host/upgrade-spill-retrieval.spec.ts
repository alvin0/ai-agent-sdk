import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createMemorySpillStore, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fixture } from "./upgrade-fixture"

const dump = defineTool({ name: "dump", description: "dump", parameters: { type: "object" },
  maxOutputTokens: 12, execute: () => "abcdefghij".repeat(40) })

async function readRecord(make: (trace: string[]) => object) {
  const trace: string[] = []
  const spillStore = { ...createMemorySpillStore(), async save() { return make(trace) } }
  const replies = [batch(call("a", "dump")), answer("x")]
  const f = await fixture({ def: { tools: [dump], model: "gpt-6-luna" }, session: { spillStore }, replies })
  await f.run()
  if (!("history" in f.session)) throw Error("the test must use an agent session")
  const results = f.session.history.entries().flatMap(({ event }) =>
    event.kind === "tool-result" ? [{ meta: event.result.meta, content: event.result.content }] : [])
  return { results, trace }
}

async function sample() {
  const saved = { locator: "L1", bytes: 400 }
  return {
    missing: await readRecord(() => saved),
    nullValue: await readRecord(() => ({ ...saved, retrieval: null })),
    present: await readRecord(trace => ({
      get bytes() { trace.push("bytes"); return 400 },
      get retrieval() { trace.push("retrieval"); return { toString() { trace.push("text"); return "read it" } } },
      get locator() { trace.push("locator"); return "L1" },
    })),
    failure: await readRecord(() => ({ ...saved, get retrieval() { throw Error("full") } })),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("renders a store receipt with a missing retrieval hint and falls back after a failed read", async () => {
  const text = readFileSync(join(dirname(parity), "spill_retrieval.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(text))
})
