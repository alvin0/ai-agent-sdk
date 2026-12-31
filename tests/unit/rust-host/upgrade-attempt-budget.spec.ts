import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  createUserMessage, defineAgent, ModelAdapter, ModelError, ModelRegistry, withFailover,
  type GenerateOptions, type ModelInvocationContext, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, History, runAgent, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, call, round, say, tool } from "./upgrade-fixture"

const route = { provider: "p", model: "gpt-6-luna" }
const limits = { maxTotalTokens: 250, finalReportReserveTokens: 0 }
type Case = "sent" | "not-sent" | "total" | "open" | "failover" | "summary"

class Retry extends ModelAdapter {
  calls = 0
  constructor(readonly mode: Case) { super() }
  override async resolveModel(provider: string, id: string) {
    return { provider, id, name: id, inputModalities: ["text" as const], context: { contextWindow: 32000 } }
  }
  override async *stream(input: GenerateOptions, context?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
    const mode = this.mode
    if (++this.calls > (mode === "failover" ? 2 : 1)) {
      yield* answer("done")
      return
    }
    context!.declareProviderAttemptAccounting!()
    const start = () => context!.startProviderAttempt!({
      provider: input.provider, model: input.model, method: "POST", origin: "https://example.invalid",
    })
    if (input.provider === "p" && mode !== "total") {
      const first = await start()
      const dispatchState = mode === "not-sent" ? "not-sent" : "sent"
      first.end({ status: "error", dispatchState, reported: { inputTokens: 100 }, usageFinal: false })
      if (mode === "failover") throw new ModelError("offline", "TRANSPORT")
    }
    const retry = await start()
    const reported = { totalTokens: 220 }
    if (mode === "open") yield { type: "usage-progress", usage: reported, attemptId: retry.attemptId }
    else retry.end({ status: "success", dispatchState: "sent", reported })
    const chunks = mode === "summary" ? round([say("summary")]) : round([call()], "tool-calls")
    yield* chunks.filter(chunk => chunk.type !== "usage")
  }
}

function setup(mode: Case) {
  const registry = new ModelRegistry()
  const model = new Retry(mode)
  const spill = [route, { ...route, provider: "backup" }].map(info => ({ ...info, adapter: model }))
  registry.registerAdapter(["p"], mode === "failover" ? withFailover(spill) : model)
  const history = new History()
  const text = mode === "summary" ? "detail ".repeat(150) : "check"
  for (let i = 0; i < (mode === "summary" ? 12 : 1); i++) {
    history.append({ kind: "user", message: createUserMessage({ source: { kind: "user" },
      content: [{ type: "text", text }] }) })
  }
  return { history, model, registry }
}

async function run(mode: Case) {
  const { history, model, registry } = setup(mode)
  let executed = 0
  const agent = defineAgent({ ...route, id: "support", instructions: "Look it up.", maxTurns: 4,
    compaction: mode === "summary" ? { thresholdRatio: 0.022, retainTokens: 50, compactionRetries: 0 } : false,
    tools: [tool(() => ++executed)] })
  const session = agent.createSession({ history, registry, runtimeLimits: limits })
  try {
    const run = session.stream("check")
    let stop
    for await (const event of run) {
      if (event.type !== "turn-end") continue
      const { reason, steps } = event.outcome
      stop = { steps, reason: reason.kind === "usage-unavailable"
        ? { kind: reason.kind, identified: !!reason.modelCallId } : reason }
    }
    const report = await run.report
    const usage = report.usage
    return {
      mode, ...stop, calls: model.calls, executed, budget: usage.budgetTokens, reported: usage.reported,
      attempts: report.modelCalls[0]!.attempts.map(({ dispatchState, reported }) => ({ dispatchState, reported })),
    }
  } finally {
    await session.close()
  }
}

async function direct() {
  const { history, model, registry } = setup("sent")
  const tools = new ToolRegistry()
  let executed = 0
  tools.register(tool(() => ++executed))
  for await (const event of runAgent({ history, registry, tools, config: route, bounds: limits })) {
    if (event.type === "turn-end") {
      const { steps, reason, usageReport } = event.outcome
      return { steps, reason, calls: model.calls, executed, budget: usageReport.budgetTokens }
    }
  }
  throw new Error("no terminal event")
}

async function lead() {
  const { registry, model } = setup("sent")
  let executed = 0
  const define = (id: string) => defineAgent({ ...route, id, instructions: "Help.",
    tools: [tool(() => ++executed)] })
  const team = createManagedAgentTeam({ registry, lead: define("lead"), workerTemplate: define("worker"),
    leadSessionOptions: { runtimeLimits: limits } })
  try {
    await team.run("check")
    const member = team.snapshot().members.find(row => row.name === "lead")
    return { budget: member?.usage?.budgetTokens, calls: model.calls, executed }
  } finally {
    await team.dispose()
  }
}

async function sample() {
  return { team: await lead(), direct: await direct(), rows: [
    await run("sent"), await run("not-sent"), await run("total"), await run("open"),
    await run("failover"), await run("summary"),
  ] }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("accounts for partial and total-only attempts before dispatching the next step", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "attempt_budget.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
