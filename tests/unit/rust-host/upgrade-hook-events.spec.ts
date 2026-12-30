import {
  DEFAULT_HOOK_TIMEOUT_MS, DEFAULT_STOP_HOOK_CONTINUATION_LIMIT, HOOK_EVENT_NAMES, HOOK_MATCH_FIELD,
  type HookEventName, type HookInput,
} from "@alvin0/ai-agent-sdk-core/agent"
import { commandHook, HookHandlerError, httpHook, loadHooksSettings } from "@alvin0/ai-agent-sdk-hooks-node"
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"

const call = { toolName: "read", toolCallId: "call", parentCallId: "program", args: { keepCase: 5 } }
const result = { isError: false, value: "ok", content: [{ type: "text", text: "ok" }] }
const failure = { code: "SERVER", message: "failed" }
const end = { lastAssistantMessage: "finished", stopHookActive: true }
const task = { taskId: "job", subject: "compare", assignee: "writer" }
const change = { fromProvider: "local", fromModel: "small", toProvider: "backup", toModel: "large" }
const fields: Record<HookEventName, object> = {
  SessionStart: { source: "resume" },
  SessionEnd: { reason: "reset" },
  UserPromptSubmit: { prompt: "ask", message: { role: "user", id: "ask", content: [{ type: "text", text: "ask" }] } },
  PreToolUse: { ...call, rawArguments: '{"keepCase":5}' },
  PermissionRequest: { ...call, reason: "review" },
  PermissionDenied: { ...call, reason: "blocked", by: "approver" },
  PostToolUse: { ...call, result, durationMs: 12 },
  PostToolUseFailure: {
    ...call, error: failure, result: { isError: true, content: [], error: failure }, durationMs: 16,
  },
  PostToolBatch: { calls: [{ toolName: "read", toolCallId: "call", isError: true }] },
  Stop: { ...end, reason: { kind: "completed" } },
  StopFailure: { error: failure, reason: { kind: "error", failure } },
  PreCompact: { trigger: "pressure" },
  PostCompact: { trigger: "manual", summary: "shorter" },
  SubagentStart: { task: "proofread" },
  SubagentStop: end,
  TaskCreated: { ...task, description: "two versions" },
  TaskCompleted: task,
  InstructionsLoaded: { source: "notes", loadReason: "skill-activated", id: "proofread" },
  PreModelSwitch: change,
  PostModelSwitch: change,
  Notification: { notificationType: "approval-pending", message: "authorize this call" },
}

function input(hookEventName: HookEventName) {
  return { hookEventName, agentId: "writer", agentType: "editor", turn: 3, step: 4, conversationId: "chat",
    runId: "work", signal: new AbortController().signal, ...fields[hookEventName] } as HookInput
}

const url = "http://127.0.0.1:1/hooks"
async function wire() {
  const log: unknown[] = []
  const send = httpHook({ url, headers: { "X-Mode": "record" }, fetch: async (address, init) => {
    const headers = new Headers(init?.headers)
    expect([String(address), init?.method, init?.redirect]).toEqual([url, "POST", "error"])
    expect([headers.get("x-mode"), headers.get("content-type")]).toEqual(["record", "application/json"])
    const { cwd, ...event } = JSON.parse(String(init?.body))
    expect(cwd).toBe(process.cwd())
    log.push(event)
    return new Response('{"systemMessage":"delivered"}')
  } })
  for (const name of HOOK_EVENT_NAMES) {
    expect(await send(input(name))).toMatchObject({ systemMessage: "delivered" })
  }
  return log
}

async function command() {
  const script = [
    "let body = ''",
    "process.stdin.on('data', chunk => body += chunk)",
    "process.stdin.on('end', () => { const {cwd,...event} = JSON.parse(body)",
    "console.log(JSON.stringify({systemMessage:JSON.stringify(event)})) })",
  ].join("\n")
  const send = commandHook({ command: process.execPath, args: ["-e", script] })
  const answer = await send(input("PermissionDenied"))
  return JSON.parse(answer?.systemMessage ?? "null") as unknown
}

function settings() {
  const projectDir = mkdtempSync(join(process.cwd(), "hook-families-"))
  try {
    const hooks = Object.fromEntries(HOOK_EVENT_NAMES.map(name => [name, [{ hooks: [{ type: "http", url }] }]]))
    writeFileSync(join(projectDir, "hooks.json"), JSON.stringify({ hooks }))
    const registry = loadHooksSettings({ projectDir, files: ["hooks.json"] })
    return Object.keys(registry).sort()
  } finally {
    rmSync(projectDir, { force: true, recursive: true })
  }
}

async function replies() {
  const decisions = {
    PreToolUse: { permissionDecision: "ask", permissionDecisionReason: "review", updatedInput: { path: "notes" } },
    PermissionRequest: { decision: { behavior: "allow", updatedInput: { path: "safe" } } },
    PostToolUse: { updatedToolOutput: "corrected" },
    PreCompact: { customInstructions: "keep the reasons" },
    PreModelSwitch: { permissionDecision: "ask", permissionDecisionReason: "keep selection" },
  }
  const answers = []
  for (const [hookEventName, extra] of Object.entries(decisions)) {
    const hookSpecificOutput = { hookEventName, ...extra }
    const send = httpHook({ url, fetch: async () => new Response(JSON.stringify({ hookSpecificOutput })) })
    answers.push(await send(input(hookEventName as HookEventName)))
  }
  return answers
}

async function diagnostics() {
  const projectDir = mkdtempSync(join(process.cwd(), "hook-diagnostics-"))
  try {
    const notes: unknown[] = []
    const command = { type: "command", command: process.execPath, args: ["-e", "console.log('{\"unknown\":1}')"] }
    const hooks = { PermissionDenied: [{ hooks: [{ type: "unknown" }, command] }] }
    const file = join(projectDir, "hooks.json")
    writeFileSync(file, JSON.stringify({ hooks }))
    const registry = loadHooksSettings({ projectDir, files: ["hooks.json"],
      onDiagnostic: item => notes.push([item.event, item.file === file, item.key ?? null, item.message]),
    })
    await registry.PermissionDenied?.[0]?.handler(input("PermissionDenied") as HookInput<"PermissionDenied">)
    return notes
  } finally {
    rmSync(projectDir, { force: true, recursive: true })
  }
}

async function exercise() {
  return {
    events: HOOK_EVENT_NAMES, match: HOOK_MATCH_FIELD,
    timeout: DEFAULT_HOOK_TIMEOUT_MS, continuations: DEFAULT_STOP_HOOK_CONTINUATION_LIMIT,
    wire: await wire(), command: await command(), settings: settings(),
    replies: await replies(), diagnostics: await diagnostics(),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "hook_events.json"), "utf8"))
it("delivers every lifecycle payload and identity over hooks and file registrations", async () => {
  expect(await exercise()).toEqual(expected)
})

it("classifies a failed command launch as a handler failure", async () => {
  const send = commandHook({ command: "./missing-test-hook-4bb861b" })
  await expect(send(input("PermissionDenied"))).rejects.toBeInstanceOf(HookHandlerError)
})
