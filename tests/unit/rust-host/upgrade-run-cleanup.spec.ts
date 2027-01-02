import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  defineAgent, ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, fixture, sleep } from "./upgrade-fixture"

class Lease extends ModelAdapter {
  readonly control = new AbortController()
  released = false

  constructor(readonly mode: string) { super() }

  async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
    try {
      if (this.mode.startsWith("cancel")) this.control.abort(Error("external"))
      if (this.mode.startsWith("limit")) {
        yield* answer("done")
        return
      }
      if (this.mode.endsWith("stuck")) await new Promise<void>(() => {})
      if (!input.signal?.aborted) {
        await new Promise<void>(done => input.signal?.addEventListener("abort", () => done(), { once: true }))
      }
    } finally {
      if (this.mode === "limit-stuck") await new Promise<void>(() => {})
      await sleep(5)
      this.released = true
    }
  }
}

async function run(mode: string) {
  const lease = new Lease(mode)
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], lease)
  const agent = defineAgent({ id: "a", provider: "p", model: "test", instructions: "go" })
  const session = agent.createSession({ registry, runtimeLimits: {
    ...mode.startsWith("total") ? { modelTimeoutMs: 100 } : { modelIdleTimeoutMs: 100 },
    teardownTimeoutMs: 80, ...mode.startsWith("limit") ? { maxModelStreamEvents: 1 } : {},
  } })
  try {
    const stream = session.stream("one", { signal: lease.control.signal })
    try { for await (const _ of stream) { /* drain */ } } catch { /* report is still available */ }
    const report = await stream.report
    const call = report.modelCalls[0]
    const codes = report.errors.map(e => e.code)
    return { mode, call: call?.status, released: lease.released, status: report.status, codes }
  } finally {
    await session.close()
  }
}

async function toolTimeout() {
  const wait = defineTool({ name: "t", description: "t", parameters: { type: "object" },
    execute: async (_, ctx) => {
      await new Promise<void>(done => ctx.signal?.addEventListener("abort", () => done(), { once: true }))
      return 1
    },
  })
  const f = await fixture({ def: { tools: [wait] }, replies: [batch(), answer()],
    session: { runtimeLimits: { maxToolDurationMs: 100, toolTeardownTimeoutMs: 80 } } })
  await f.run()
  return f.events.find(e => e.type === "tool-result")?.result?.error?.code
}

it("bounds model cleanup and distinguishes a tool deadline from an unresponsive tool", async () => {
  const rows = []
  const modes = ["timeout", "timeout-stuck", "total", "total-stuck", "cancel", "cancel-stuck", "limit", "limit-stuck"]
  for (const mode of modes) rows.push(await run(mode))
  const data = { rows, tool: await toolTimeout() }
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  expect(data).toEqual(JSON.parse(readFileSync(join(dirname(parity), "run_cleanup.json"), "utf8")))
})
