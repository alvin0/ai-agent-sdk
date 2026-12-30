import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, defineAgent, type GenerateOptions } from "@alvin0/ai-agent-sdk-core"
import { answer, round, say, Script } from "./upgrade-fixture"

const picture = (data: string) => ({ type: "image", source: { kind: "base64", mediaType: "image/png", data } })
const show = () => round([picture("YQ=="), picture("Yg=="), say("pictures")])

async function collect(persist: "keep" | "drop-pruned", custom: boolean) {
  const model = new Script([show(), answer("second"), answer("third"), answer("resume")])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new class extends ModelAdapter {
    override async resolveModel(provider: string, id: string) {
      return { provider, id, name: id, inputModalities: ["text" as const, "image" as const] }
    }
    override async *stream(input: GenerateOptions) { yield* model.stream(input) }
  }())
  const info: unknown[] = []
  const events: string[] = []
  const watch = { onEvent(event: { type: string }) { events.push(event.type) } }
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "x", compaction: false })
  const placeholder = (image: unknown) => { info.push(image); return "omitted" }
  const imageRetention = { keepLatest: 1, persist, ...(custom ? { placeholder } : {}) }
  const session = agent.createSession({ registry, imageRetention })
  try {
    const results = []
    for (const prompt of ["paint", "again", "once more"]) results.push(await session.run(prompt, watch))
    const stats = session.imageRetentionStats()
    const snapshot = session.snapshot()
    const saved = JSON.stringify(snapshot).includes("YQ==")
    const restored = agent.resumeSession({ registry, imageRetention, snapshot })
    try {
      const before = restored.imageRetentionStats()
      results.push(await restored.run("resume", watch))
      const requests = model.requests.map(request =>
        request.messages.flatMap(m => m.role === "assistant" ? m.content : []))
      const reports = results.map(({ report, text }) => ({ text, status: report.status,
        calls: report.modelCalls.length,
        attempts: report.modelCalls.flatMap(c => c.attempts).length, total: report.usage.reported.totalTokens }))
      return { persist, custom, stats, saved, before, after: restored.imageRetentionStats(),
        info, requests, reports, events }
    } finally { await restored.close() }
  } finally { await session.close() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const cases = JSON.parse(readFileSync(join(dirname(parity), "images.json"), "utf8")) as {
  persist: "keep" | "drop-pruned"; custom: boolean
}[]

it.each(cases)("retains images across requests and restore with persist=$persist custom=$custom", async row => {
  expect(await collect(row.persist, row.custom)).toEqual(row)
})

it("rejects an image retention window above the public maximum", () => {
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "x" })
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  expect(() => agent.createSession({ registry, imageRetention: { keepLatest: 100001 } }))
    .toThrow("imageRetention.keepLatest must be an integer from 0 to 100000")
})
