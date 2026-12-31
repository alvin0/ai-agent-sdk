// Reference: 0.1.19, with its QuickJS worker enforcing the wall limit.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createCodeModeTool, type CodeModeExecutor } from "@alvin0/ai-agent-sdk-code-mode"
import { createQuickJsCodeExecutor } from "@alvin0/ai-agent-sdk-code-mode-quickjs"
import { defineTool } from "@alvin0/ai-agent-sdk-core/tools"
import { answer, batch, call, fixture, sleep } from "./upgrade-fixture"
import { question } from "./upgrade-direct-fixture"
import { gate } from "./team-script-fixture"

function executor(started: ReturnType<typeof gate>[], name: string): CodeModeExecutor {
  return {
    id: "fixture",
    async execute(_, bridge) {
      const active = started.shift()!
      void bridge.call(name, name === "child" ? {} : question).catch(() => {})
      await active.passed()
      return { logs: [], result: "left" }
    },
  }
}

function childTool(events: string[], started: ReturnType<typeof gate>[], deaf: boolean) {
  return defineTool({
    name: "child", description: "child", parameters: { type: "object" },
    async execute(_, ctx) {
      events.push("body")
      started.shift()!.open()
      if (deaf) {
        await sleep(1200)
        events.push("child done")
        return 7
      }
      await new Promise<void>(resolve => ctx.signal?.addEventListener("abort", () => { resolve() }))
      events.push("child aborted")
      throw new Error("aborted")
    },
  })
}

function policies(mode: string, events: string[], active: ReturnType<typeof gate>[]) {
  async function request() {
    events.push(mode)
    active.shift()!.open()
    await sleep(250)
    return "allow"
  }
  if (mode === "question") return { userInput: { request } }
  if (mode === "approval") return {
    approvals: { request },
    interceptors: [{ name: "policy", before({ toolName }: { toolName: string }, next: () => unknown) {
      return toolName === "child" ? { kind: "ask", reason: "check" } : next()
    } }],
  }
  return {}
}

function limitsFor(mode: string) {
  if (mode === "ledger") return { ledgerLimits: { maxToolCalls: 1 } }
  return {}
}

async function scenario(mode: string) {
  const events: string[] = []
  const started = [gate(), gate()]
  const active = [...started]
  const wait = defineTool({ name: "wait", description: "wait", parameters: { type: "object" },
    async execute() { events.push("wait"); return 1 } })
  const child = childTool(events, active, mode.includes("deaf"))
  const wall = mode.startsWith("wall")
  const name = mode === "question" ? "request_user_input" : "child"
  const code = createCodeModeTool({
    limits: { wallMs: wall ? 750 : 60_000 },
    executor: wall ? createQuickJsCodeExecutor() : executor(started, name),
  })
  const program = (id: string) => batch(call(id, code.name, '{"code":"return tools.child({})"}'))
  const limits = mode === "budget" ? { maxToolCalls: 2 } : {}
  const f = await fixture({
    def: { ...limits, mode: mode === "question" ? "deep-human-in-loop" : "basic", tools: [child, wait, code] },
    replies: [program("a"), mode.includes("again") ? program("b") : batch(call("b", "wait", "{}")), answer("end")],
    session: {
      ...policies(mode, events, active),
      ...limitsFor(mode),
      experimentalPrograms: [{ tool: code.name, allow: [name], maxCalls: 3 }],
    },
  })
  const response = await f.run().catch((error: Error) => ({ failure: error.message }))
  if ("failure" in response) return { mode, events, message: response.failure }
  if (!("outcome" in response)) throw Error("expected agent response")
  const results = f.model.requests.at(-1)?.messages.flatMap(m => m.content.flatMap(b =>
    b.type === "tool-result" ? b.content.flatMap(c => c.type === "text" ? [c.text] : []) : []))
  return { mode, events, text: response.text, calls: response.outcome.toolCalls, results }
}

it("settles abandoned program children before another body or program", async () => {
  const rows = []
  for (const end of ["leave", "wall"]) {
    for (const next of ["", " again"]) {
      for (const child of ["", " deaf"]) rows.push(await scenario(end + next + child))
    }
  }
  for (const mode of ["approval", "question", "budget", "ledger"]) rows.push(await scenario(mode))
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  expect(rows).toEqual(JSON.parse(readFileSync(join(dirname(parity), "program_end.json"), "utf8")))
}, 30000)
