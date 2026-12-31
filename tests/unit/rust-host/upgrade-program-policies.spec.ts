import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { defineTool } from "@alvin0/ai-agent-sdk-core/tools"
import { batch, call, fixture, say, sleep } from "./upgrade-fixture"
import { question } from "./upgrade-direct-fixture"

interface Review { toolName: string }

function ancestry(events: string[]) {
  function handler(input: Review & { hookEventName: string, parentCallId?: string }) {
    events.push([input.hookEventName, input.toolName, input.parentCallId ?? "-"].join(" "))
  }
  return {
    PreToolUse: [{ handler }], PermissionRequest: [{ handler }], PermissionDenied: [{ handler }],
    PostToolUse: [{ handler }], PostToolUseFailure: [{ handler }],
  }
}

function handlers(mode: string, events: string[]) {
  return {
    lifecycleHooks: ancestry(events),
    approvals: {
      async request() {
        events.push("approval")
        return mode === "deny" ? "deny" : "allow"
      },
    },
    userInput: {
      async request() {
        events.push("question")
        if (mode === "timeout") return new Promise(() => {})
        if (mode === "wait") await sleep(500)
        if (mode === "abort") return "abort"
        if (mode === "missing") return { answers: {} }
        if (mode === "failed") throw Error("broker failed")
        return { answers: { q: { answers: ["A"] } } }
      },
    },
    interceptors: [{
      name: "policy",
      before({ toolName }: Review, next: () => unknown) {
        events.push("before " + toolName)
        if (toolName === "child" && ["allow", "deny"].includes(mode)) return { kind: "ask", reason: "check" }
        return next()
      },
      after({ toolName }: Review, _result: unknown, next: () => unknown) {
        events.push("after " + toolName)
        if (toolName === "child" && mode === "filter") {
          return { kind: "block", feedback: [say("filtered")], code: "BLOCKED" }
        }
        return next()
      },
    }],
  }
}

async function scenario(mode: string) {
  const events: string[] = []
  const children: unknown[] = []
  const ask = ["question", "abort", "missing", "failed", "timeout", "wait"].includes(mode)
  const name = ask ? "request_user_input" : "child"
  const child = defineTool({
    name: "child", description: "child", parameters: { type: "object" },
    async execute() {
      events.push("body")
      if (mode === "error") throw Error("worker failed")
      return 7
    },
  })
  const code = createCodeModeTool({
    limits: { wallMs: mode === "wait" ? 250 : 60_000 },
    executor: { id: "fixture", async execute(_, bridge) {
      events.push("start")
      children.push(await bridge.call(name, ask ? question : {}))
      if (mode === "twice" || mode === "limit") children.push(await bridge.call(name, {}))
      events.push("complete")
      return { logs: [], result: "done" }
    } },
  })
  const f = await fixture({
    def: { mode: ask ? "deep-human-in-loop" : "basic", tools: [child, code] },
    replies: [batch(call("a", code.name, '{"code":"go"}'))],
    session: {
      ...handlers(mode, events),
      runtimeLimits: { userInputTimeoutMs: mode === "timeout" ? 20 : 2000 },
      experimentalPrograms: [{ tool: code.name, allow: [name], maxCalls: mode === "limit" ? 1 : 3 }],
    },
  })
  const response = await f.run()
  if (!("outcome" in response)) throw Error("expected agent response")
  return { mode, events, children, text: response.text, total: response.outcome.toolCalls }
}

async function exercise() {
  const rows = []
  for (const mode of [
    "pass", "error", "twice", "limit", "allow", "deny", "filter",
    "question", "abort", "missing", "failed", "timeout", "wait",
  ]) {
    rows.push(await scenario(mode))
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "program_policies.json"), "utf8"))
it("routes program child calls through the same tool policy, approvals and questions", async () => {
  expect(await exercise()).toEqual(expected)
})
