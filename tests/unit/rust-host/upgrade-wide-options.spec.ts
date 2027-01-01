import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { AgentMemory, type AgentSession } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, fixture } from "./upgrade-fixture"

const large = Number.MAX_SAFE_INTEGER
const text = "one two three four five six seven eight nine ten ".repeat(60)

async function compact(options: object) {
  const replies = [answer(text), answer(text), answer(text), answer("short summary")]
  const compaction = { maxInputTokens: 100000, ...options }
  const f = await fixture({ replies, session: { compaction } })
  for (let i = 0; i < 3; i++) await f.run(text)
  const checkpoint = await f.session.compact()
  return [checkpoint?.summary, f.model.requests.length]
}

async function memory(shared: boolean) {
  const limits = { maxItems: large, maxItemChars: large, maxInjectedChars: large, maxStoredChars: large }
  const f = await fixture({ def: { memory: limits }, session: shared ? { memory: new AgentMemory([], limits) } : {} })
  const session = f.session as AgentSession
  session.memory.remember({ id: "letter", content: "Fact from memory", kind: "fact" })
  const reply = await f.run()
  return [reply.text, JSON.stringify(f.model.requests[0]?.messages).includes("Fact from memory")]
}

async function sample() {
  return { memory: await memory(false), shared: await memory(true),
    tool: await compact({ maxToolResultChars: large }),
    input: await compact({ maxSummaryInputChars: large }),
    request: await compact({ maxSummaryRequestChars: large }),
    retries: await compact({ compactionRetries: large, maxOverflowRetries: large }) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("accepts safe integer limits through the session and summary packets", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "wide_options.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
