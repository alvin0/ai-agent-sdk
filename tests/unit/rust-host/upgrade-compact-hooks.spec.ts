import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { answer, fixture } from "./upgrade-fixture"

interface Input {
  trigger: string
  summary?: string
  turn?: number
  step?: number
  runId?: string
  conversationId?: string
}

function capture(kind: string, calls: unknown[]) {
  return Object.fromEntries(["PreCompact", "PostCompact"].map(name => [name, [{ handler(e: Input) {
    calls.push([name, e.trigger, e.summary ?? null, !!e.conversationId, !!e.runId, e.turn ?? null, e.step ?? null])
    if (kind === name) return { continue: false, stopReason: "halt" }
    if (kind === "block" && name === "PreCompact") return { decision: "block", reason: "wait" }
    if (name === "PreCompact") return { customInstructions: "preserve the timeline" }
    return {}
  } }]]))
}

async function scenario(auto: boolean, kind: string) {
  const calls: unknown[] = []
  const compaction = { auto, retainTokens: 20, maxInputTokens: 1000 }
  const f = await fixture({ def: { compaction, tools: [] }, session: { lifecycleHooks: capture(kind, calls) },
    replies: [answer(), answer("short"), answer()] })
  await f.run("one two three four five six seven eight nine ten ".repeat(180))
  let status: unknown
  try {
    status = auto ? (await f.run("two")).report.status : (await f.session.compact())?.summary ?? null
  } catch (e) {
    status = [(e as { code?: string }).code ?? null, (e as Error).message]
  }
  const requests = f.model.requests.map(request => JSON.stringify(request).includes("preserve the timeline"))
  return { auto, kind, calls, status, requests }
}

async function exercise() {
  const results = []
  for (const auto of [true, false]) {
    for (const kind of ["pass", "block", "PreCompact", "PostCompact"]) {
      results.push(await scenario(auto, kind))
    }
  }
  return results
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "compact_hooks.json"), "utf8"))
it("runs matched pre and post compact hooks around manual and automatic summaries", async () => {
  expect(await exercise()).toEqual(expected)
})
