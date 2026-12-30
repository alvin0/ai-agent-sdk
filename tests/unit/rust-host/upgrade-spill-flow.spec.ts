import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createMemorySpillStore, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, bare, batch, call, fixture } from "./upgrade-fixture"

const payload = "A🚀β\nfoofoo\nbar\nzoox\nfoofoo\n" + "abcdefghij".repeat(16)
const dump = defineTool({ name: "dump", description: "dump", parameters: { type: "object" },
  maxOutputTokens: 12, execute: () => payload })
const locator = "spill:dump:1"

function reads() {
  const read = (id: string, args: object) => call(id, "read_tool_output", JSON.stringify({ locator, ...args }))
  return batch(read("page", { offset: 1.8, limit: 3 }), read("find", { pattern: "^(foo)\\1$" }),
    read("gone", { locator: "missing" }))
}

async function exercise(fails: boolean) {
  const memory = createMemorySpillStore()
  const saves: unknown[] = []
  const spillStore = { ...memory, save(...args: Parameters<typeof memory.save>) {
    saves.push(args)
    if (fails) throw Error("full")
    return memory.save(...args)
  } }
  const replies = [batch(call("a", "dump")), ...(fails ? [] : [reads()]), answer()]
  const def = { model: "gpt-6-luna", tools: [dump], compaction: false, memory: false }
  const session = { spillStore }
  const run = await fixture({ replies, def, session })
  const { report, outcome, text } = bare(await run.run())
  const events = run.events.map(event => event.type).filter(kind => kind.startsWith("tool-"))
  if (!("history" in run.session)) throw Error("the fixture must use an agent session")
  const results = run.session.history.entries().flatMap(({ event }) => {
    if (event.kind !== "tool-result") return []
    if (event.result.isError) throw Error("tool failure")
    const { value, meta, content, isError } = event.result
    return [{ value, meta, content, isError }]
  })
  return { fails, saves, results, events, status: report.status, text, tokens: report.usage.reported.totalTokens,
    calls: report.modelCalls.length, attempts: report.modelCalls.map(row => row.attempts.length),
    tools: outcome.toolCalls, names: run.model.requests[0]?.tools?.map(t => t.name) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const cases = JSON.parse(readFileSync(join(dirname(parity), "spill-flow.json"), "utf8")) as { fails: boolean }[]

it.each(cases)("publishes the ordered spill or truncation receipts when saving fails=$fails", async row => {
  expect(await exercise(row.fails)).toEqual(row)
})

it("reserves the read name only when the session mounts a store", async () => {
  const memory = createMemorySpillStore()
  const tool = defineTool({ name: "read_tool_output", description: "custom", parameters: { type: "object" },
    execute: () => "done" })
  const def = { tools: [tool], model: "gpt-6-luna", memory: false }
  await expect(async () => {
    const mock = await fixture({ def, session: { spillStore: memory } })
    await mock.run()
  }).rejects.toThrow('tool name "read_tool_output" is reserved by the selected agent mode')
})
