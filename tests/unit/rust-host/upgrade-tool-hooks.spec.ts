import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineTool, type HookInput, type HooksConfig, type ToolInterceptor } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fixture } from "./upgrade-fixture"

type Log = unknown[]
const raw = '{ "v": 1 }'
function operation(kind: string, log: Log) {
  return defineTool({
    name: "deliver", description: "Send", parameters: { type: "object" },
    parse(args) {
      if (!args || typeof args !== "object") throw Error("object required")
      return args
    },
    isConcurrencySafe() { log.push("classify"); return true },
    execute(args) {
      log.push(["execute", args])
      if (kind === "failed") throw Error("offline")
      return "sent"
    },
  })
}

function admissions(kind: string, log: Log): HooksConfig {
  const second = kind === "conflict" ? 4 : 2
  return {
    PreToolUse: [
      { matcher: "absent", handler() { log.push("miss") } },
      { matcher: /^del/, handler(input) {
        log.push(["pre", input.toolName, input.toolCallId, input.rawArguments, input.args, identity(input)])
        if (kind === "deny") return { decision: "deny", reason: "not allowed" }
        if (kind === "throw") throw Error("policy failed")
        if (kind === "stop") return { continue: false, stopReason: "halt here" }
        if (kind === "invalid") return { updatedArgs: "wrong" }
        if (kind === "ask") return { decision: "ask", reason: "confirm" }
        return { updatedArgs: { v: 2 } }
      }, onFailure: "block" },
      { matcher: "read|deliver", handler(input) {
        log.push(["peer", input.args])
        if (kind === "conflict" || kind === "same") return { updatedArgs: { v: second } }
        return undefined
      } },
    ],
    PermissionRequest: [{ handler(input) {
      log.push(["permission", input.args, input.reason ?? null, identity(input)])
      if (kind === "reject") return { decision: "deny", reason: "forbidden" }
      if (kind === "revoke") return { decision: "abort", reason: "withdrawn" }
      if (kind === "broker") return {}
      return { decision: "allow", updatedArgs: { v: 3 } }
    } }],
    PermissionDenied: [{ handler(input) {
      log.push(["denied", input.args, input.by, input.reason])
      return { systemMessage: "denied" }
    } }],
    Notification: [{ handler(input) {
      log.push(["notice", input.notificationType, input.message])
    } }],
  }
}

function identity(input: HookInput) {
  return [input.turn ?? null, input.step ?? null, !!input.conversationId, !!input.runId]
}

function results(kind: string, log: Log): HooksConfig {
  return {
    PostToolUse: [{ handler(input) {
      log.push(["post", input.args, input.result.isError ? null : input.result.value, identity(input)])
      if (kind === "block") return { decision: "block", reason: "discard" }
      return { updatedResult: [{ type: "text", text: "redacted" }] }
    } }],
    PostToolUseFailure: [{ handler(input) {
      log.push(["failure", input.args, input.error.message, input.result.isError, identity(input)])
    } }],
    PostToolBatch: [{ handler(input) {
      log.push(["batch", input.calls.map(c => [c.toolName, c.toolCallId, c.isError]), identity(input)])
      if (kind === "batch-block") return { decision: "block", reason: "check again" }
      return undefined
    } }],
  }
}

function policies(kind: string, log: Log): ToolInterceptor[] {
  if (kind === "bare") return []
  return [{
    name: "policy",
    async before(input) {
      log.push(["before", input.args])
      return { kind: "ask", reason: "verify" }
    },
    async after(input) {
      log.push(["after", input.args])
      return { kind: "accept" }
    },
  }]
}

async function scenario(kind: string) {
  const log: Log = []
  const messages: unknown[] = []
  const task = await fixture({
    def: { tools: [operation(kind, log)] },
    session: {
      lifecycleHooks: { ...admissions(kind, log), ...results(kind, log) },
      interceptors: policies(kind, log),
      approvals: { async request(input: { args: unknown; reason?: string }) {
        log.push(["approval", input.args, input.reason])
        return "allow"
      } },
      ...kind === "both" ? { hooks: { afterToolBatch() { log.push("turn-batch") } } } : {},
    },
    replies: [batch(call("c", "deliver", raw)), answer()],
    event(e) {
      if (e.type === "hook-system-message" && "message" in e) messages.push(e.message)
    },
  })
  const status = await task.run().then(r => r.text, (e: Error & { code?: string }) => [e.code ?? null, e.message])
  const tools = task.model.requests.flatMap(r => r.messages.flatMap(m => m.content
    .flatMap(block => block.type === "tool-result" ? [block] : [])))
  return { kind, status, log, messages, tools }
}

async function exercise() {
  const cases = []
  for (const kind of ["bare", "deny", "ask", "reject", "revoke", "broker", "invalid", "same", "conflict",
    "throw", "stop", "failed", "block", "batch-block", "both"]) {
    cases.push(await scenario(kind))
  }
  return cases
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "tool_hooks.json"), "utf8"))
it("reviews tool admission, permission and publication through the lifecycle registry", async () => {
  expect(await exercise()).toEqual(expected)
})
