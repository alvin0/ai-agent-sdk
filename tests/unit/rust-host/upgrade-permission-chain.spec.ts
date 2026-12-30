import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ToolCallId } from "@alvin0/ai-agent-sdk-core"
import {
  defineTool, dispatchToolCall, ToolRegistry, type ToolInterceptor,
} from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fixture } from "./upgrade-fixture"

function decision(kind: string): Awaited<ReturnType<NonNullable<ToolInterceptor["permission"]>>> {
  switch (kind) {
    case "veto": return { decision: "deny" }
    case "hook": return { decision: "deny", by: "hook" }
    case "abort": return { decision: "abort" }
    case "abort-reason": return { decision: "abort", reason: "withdrawn" }
    case "retain": return {}
    case "revoke": return { updatedArgs: { n: 2 } }
    case "invalid": return { decision: "allow", updatedArgs: "broken" }
    default: return { decision: "allow", updatedArgs: { n: 2 } }
  }
}

function policy(kind: string, log: unknown[]): ToolInterceptor[] {
  return [{
    name: "initial",
    ...kind === "classify" ? { rewritesArguments() { log.push("rewrites"); return false } } : {},
    async before(ctx) {
      log.push(["before", ctx.args])
      if (kind === "allow") return { kind: "allow" }
      if (kind === "denied") return { kind: "deny", reason: "gate" }
      if (kind === "reject" && (ctx.args as { n: number }).n === 2) return { kind: "deny", reason: "revised" }
      if (kind === "missing") return { kind: "ask" }
      return { kind: "ask", reason: "sensitive" }
    },
    async permission(ctx, reason) {
      log.push(["first", ctx.args, reason ?? null])
      if (["missing", "broker", "broker-denial"].includes(kind)) return {}
      return { decision: "allow" }
    },
    async denied(ctx, reason, by) { log.push(["notice", ctx.args, reason, by]) },
  }, {
    name: "revision",
    ...kind === "classify" ? { rewritesArguments: () => false } : {},
    async permission(ctx, reason) {
      log.push(["second", ctx.args, reason ?? null])
      if (["missing", "broker", "broker-denial"].includes(kind)) return {}
      return decision(kind)
    },
    async denied(ctx, reason, by) { log.push(["second-notice", ctx.args, reason, by]) },
  }, {
    name: "last",
    ...kind === "classify" ? { rewritesArguments: () => false } : {},
    async permission(ctx, reason) {
      log.push(["last", ctx.args, reason ?? null])
      if (kind === "late-veto") return { decision: "deny", reason: "conflict" }
      return {}
    },
    async after(ctx) {
      log.push(["after", ctx.args])
      return { kind: "accept" }
    },
  }]
}

function operation(kind: string, log: unknown[]) {
  const tool = defineTool({
    name: "deliver", description: "Send", parameters: { type: "object" },
    parse(value) {
      if (typeof value !== "object" || !value) throw Error("bad payload")
      return value
    },
    isConcurrencySafe() { log.push("concurrent"); return true },
    execute(value) { log.push(["body", value]); return "ok" },
  })
  const approvals = {
    async request(input: { reason?: string; args: unknown }) {
      log.push(["broker", input.args, input.reason ?? null])
      return kind === "broker-denial" ? "deny" as const : "allow" as const
    },
  }
  return { tool, options: {
    interceptors: policy(kind, log),
    ...kind === "missing" ? {} : { approvals },
  } }
}

async function scenario(kind: string, direct: boolean) {
  const log: unknown[] = []
  const { tool, options } = operation(kind, log)
  const rawArguments = '{"n":1}'
  try {
    if (direct) {
      const catalog = new ToolRegistry()
      catalog.register(tool)
      const result = await dispatchToolCall({
        catalog, call: { callId: ToolCallId("c"), toolName: "deliver", rawArguments },
        position: { turn: 1, step: 1 }, signal: new AbortController().signal, ...options,
      })
      return { kind, log, result: result.isError ? result.error : "ok" }
    }
    const task = await fixture({ def: { tools: [tool] }, session: options,
      replies: [batch(call("c", "deliver", rawArguments)), answer()] })
    const response = await task.run()
    return { kind, log, result: response.text }
  } catch (e) {
    const { code, message } = e as { code?: string; message: string }
    return { kind, log, error: { code, message } }
  }
}

async function exercise() {
  const kinds = ["allow", "denied", "missing", "broker", "broker-denial", "veto", "hook", "abort", "abort-reason",
    "retain", "revoke", "replace", "reject", "late-veto", "invalid", "classify"]
  const sessions = [], direct = []
  for (const kind of kinds) {
    sessions.push(await scenario(kind, false))
    direct.push(await scenario(kind, true))
  }
  return { sessions, direct }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "permission_chain.json"), "utf8"))
it("preserves grants, revisions and vetoes across session and direct calls", async () => {
  expect(await exercise()).toEqual(expected)
})
