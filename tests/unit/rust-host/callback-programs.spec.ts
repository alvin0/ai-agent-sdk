import { expect, it, vi } from "vitest"
import {
  defineTool, experimentalNestedToolPort, type AgentRunError, type AgentRunEvent,
} from "../../../packages/core/src/agent/index.ts"
import { run, type Callback, type Options } from "./callback-fixture.ts"

// Approvals, lifecycle hooks and cancellation of the calls that a program
// makes. The expected results come from the TypeScript implementation.
type Input = { execute?: Callback; signal?: AbortSignal }
type Result = Awaited<ReturnType<typeof run>> & { error?: AgentRunError }

const closed = (message: string) => ({ ok: false, code: "PROGRAM_CLOSED", message })
const ask = { PreToolUse: [{ matcher: "check", handler: () => ({ decision: "ask", reason: "why" }) }] }
const approver = (answer: string) => ({ approvals: { request: () => Promise.resolve(answer) } })
const kinds = (events: readonly AgentRunEvent[]) => events.map(event => event.type)

/** A program calls "check" twice, one call after the other. */
async function runProgram(options: Options, { execute = () => "ok", signal }: Input = {}) {
  const replies: unknown[] = []
  const ports: ReturnType<typeof experimentalNestedToolPort>[] = []
  const program = defineTool({
    name: "program", description: "Program.", parameters: { type: "object" },
    async execute(_, context) {
      const port = experimentalNestedToolPort(context)
      ports.push(port)
      for (let index = 0; index < 2; index++) replies.push(await port?.call("check", {}))
      return "done"
    },
  })
  const calls = vi.fn(execute)
  const experimentalPrograms = [{ tool: "program", allow: ["check"], maxCalls: 4 }]
  const result: Result = await run({ experimentalPrograms, ...options },
    { tool: { execute: calls }, call: "program", tools: [program], ...(signal ? { signal } : {}) })
  return { ...result, replies, calls: calls.mock.calls.length, port: ports[0] }
}

it("announces the approval of a nested call on the span of that call", async () => {
  const { events, starts, replies, report } = await runProgram({ lifecycleHooks: ask, ...approver("allow") })
  const spans = starts.filter(event => "name" in event && event.name === "execute_tool check")
  const requests = events.filter(event => event.type === "approval-request")
  expect(requests).toHaveLength(2)
  expect(requests.map(event => event.trace)).toEqual(spans.map(event => event.trace))
  expect(requests[0]?.request).toMatchObject({ toolName: "check", reason: "why", args: {} })
  expect(replies).toMatchObject([{ ok: true, value: "ok" }, { ok: true, value: "ok" }])
  expect(report?.operationCounts?.["user-input"]).toMatchObject({ total: 2, success: 2 })
})

it.each([
  ["the approver", { lifecycleHooks: ask, ...approver("abort") }, "the turn was withdrawn while awaiting approval"],
  ["a permission hook", { ...approver("allow"), lifecycleHooks: {
    ...ask, PermissionRequest: [{ handler: () => ({ decision: "abort", reason: "gone" }) }],
  } }, "gone"],
])("ends the run when %s aborts a nested call", async (_, options, message) => {
  const { error, replies, calls } = await runProgram(options)
  expect(error).toMatchObject({ code: "TOOL_ABORTED", message })
  expect(replies).toEqual([
    { ok: false, code: "TOOL_ABORTED", message }, closed("an earlier tool call failed fatally"),
  ])
  expect(calls).toBe(0)
})

it.each([
  ["PreToolUse", "allow", 0], ["PermissionRequest", "allow", 0], ["Notification", "allow", 0],
  ["PermissionDenied", "deny", 0], ["PostToolUse", "allow", 1], ["PostToolUseFailure", "allow", 1],
])("closes the program when a %s hook stops the run", async (event, answer, count) => {
  const halt = { matcher: event === "Notification" ? "approval-pending" : "check",
    handler: () => ({ continue: false, stopReason: "halt" }) }
  const lifecycleHooks = { ...ask, [event]: [halt] }
  const { error, replies, calls } = await runProgram({ lifecycleHooks, ...approver(answer) },
    { execute: () => { if (event === "PostToolUseFailure") throw new Error("failed"); return "ok" } })
  expect(error).toMatchObject({ code: "LIFECYCLE_HOOK_STOP", message: "halt" })
  expect(replies).toEqual([
    { ok: false, code: "LIFECYCLE_HOOK_STOP", message: "halt" }, closed("an earlier tool call failed fatally"),
  ])
  expect(calls).toBe(count)
})

it("notifies a hook before a nested call asks for approval", async () => {
  const order: unknown[] = []
  const handler = ({ signal: _, ...input }: Options) => { order.push(input) }
  await runProgram({
    lifecycleHooks: { ...ask, Notification: [{ handler }] },
    approvals: { request: () => { order.push("asked"); return Promise.resolve("deny") } },
  })
  expect(order).toHaveLength(4)
  expect(order[0]).toMatchObject({ hookEventName: "Notification", notificationType: "approval-pending",
    message: "Awaiting approval for check" })
  expect(order[0]).not.toHaveProperty("toolName")
  expect(order[1]).toBe("asked")
})

it("tells a program that its run was cancelled", async () => {
  const controller = new AbortController()
  const result = await runProgram({}, { signal: controller.signal, execute: async () => {
    controller.abort(new Error("enough"))
    await new Promise(resolve => { setTimeout(resolve, 5) })
    return "late"
  } })
  await vi.waitFor(() => { expect(result.replies).toHaveLength(2) })
  expect(result.replies).toEqual([closed("the program was cancelled"), closed("the program was cancelled")])
  const last = kinds(result.events)
  expect(last.slice(last.lastIndexOf("tool-call"))).toEqual([
    "tool-call", "span-start", "span-end", "tool-result", "span-end", "step-end", "span-end", "turn-end", "agent-end",
  ])
})

it.each([["at once", () => "ok"], ["later", () => new Promise(resolve => { setTimeout(resolve, 2, "ok") })]])(
  "refuses a second call before the first reply, which comes %s", async (_, execute) => {
    const replies: unknown[] = []
    const program = defineTool({
      name: "program", description: "Program.", parameters: { type: "object" },
      async execute(__, context) {
        const port = experimentalNestedToolPort(context)
        replies.push(...await Promise.all([port?.call("check", {}), port?.call("check", {})]))
        replies.push(await port?.call("check", {}))
        return "done"
      },
    })
    const experimentalPrograms = [{ tool: "program", allow: ["check"], maxCalls: 2 }]
    const calls = vi.fn(execute)
    const { text } = await run({ experimentalPrograms },
      { tool: { execute: calls }, call: "program", tools: [program] })
    const busy = { code: "PROGRAM_CALL_IN_FLIGHT", message: "a program may run one tool call at a time" }
    expect(text).toBe("done")
    expect(replies).toMatchObject([{ ok: true, value: "ok" }, { ok: false, ...busy }, { ok: true, value: "ok" }])
    expect(calls).toHaveBeenCalledTimes(2)
  })

it.each([
  [1, 1, [closed("the program was cancelled"), closed("the program was cancelled")]],
  [2, 2, [{ ok: true, value: "ok" }, closed("the program was cancelled")]],
])("ends a run whose nested calls exceed %i tool calls", async (maxToolCalls, count, answers) => {
  const { error, events, replies, calls } = await runProgram({ ledgerLimits: { maxToolCalls } })
  const message = `run exceeded ${maxToolCalls} tool calls`
  expect(error).toMatchObject({ code: "LEDGER_LIMIT_EXCEEDED", message })
  await vi.waitFor(() => { expect(replies).toHaveLength(2) })
  expect(replies).toMatchObject(answers)
  expect(calls).toBe(count)
  expect(kinds(events).filter(kind => kind === "tool-result")).toEqual([])
})

it("lets a run finish when its nested calls stay within the cap", async () => {
  const { error, text } = await runProgram({ ledgerLimits: { maxToolCalls: 3 } })
  expect({ error, text }).toEqual({ error: undefined, text: "done" })
})

it("passes null to a nested call", async () => {
  const parse = vi.fn((value: unknown) => value)
  const program = defineTool({
    name: "program", description: "Program.", parameters: { type: "object" },
    execute: async (_, context) => JSON.stringify(await experimentalNestedToolPort(context)?.call("check", null)),
  })
  const experimentalPrograms = [{ tool: "program", allow: ["check"], maxCalls: 4 }]
  const { text } = await run({ experimentalPrograms }, { tool: { parse }, call: "program", tools: [program] })
  expect(parse.mock.calls).toEqual([[null]])
  expect(JSON.parse(text ?? "")).toMatchObject({ ok: true, value: "ok" })
})

it("closes the port of a program that returned", async () => {
  const { port, replies } = await runProgram({})
  expect(replies).toHaveLength(2)
  await expect(port?.call("check", {})).resolves.toEqual(closed("the program has ended"))
  expect(port?.load("handle")).toEqual({
    ok: false, code: "PROGRAM_RESULT_UNAVAILABLE", message: "no retained result is available",
  })
  expect(port?.release("handle")).toBe(false)
})
