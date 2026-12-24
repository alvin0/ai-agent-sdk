import { expect, it, vi } from "vitest"
import { createMessage } from "../../../packages/core/src/index.ts"
import { interceptor, run, type Callback } from "./callback-fixture.ts"

// A decision can be an instance of a class, or a value that no operation can
// read. The expected results come from the TypeScript implementation.
const inherit = (fields: object) => Object.create(fields) as unknown
class Restricted {
  get kind() { return "deny" }
  get reason() { return "restricted" }
}
const revoked = () => {
  const { proxy, revoke } = Proxy.revocable({}, {})
  revoke()
  return proxy
}
const denied = (reason: string) => ({ kind: "completed", text: `[TOOL_DENIED] ${reason}` })

it("reads a tool decision from the value that the hook returned", async () => {
  expect(await run(interceptor({ before: () => new Restricted() }))).toMatchObject(denied("restricted"))
  expect(await run(interceptor({ before: () => inherit({ kind: "deny", reason: "policy" }) })))
    .toMatchObject(denied("policy"))
  expect(await run(interceptor({ before: () => inherit({ kind: "ask", reason: "review" }) })))
    .toMatchObject(denied("review"))
})

it("reads a step decision from the value that the hook returned", async () => {
  for (const decision of [
    inherit({ kind: "reject", reason: "stop" }), { kind: "reject", reason: "stop", prepend: null, messages: 5 },
  ]) {
    const result = await run({ hooks: { beforeStep: () => decision } })
    expect(result).toMatchObject({ kind: "error", text: undefined })
  }
  expect(await run({ hooks: { beforeStep: () => ({ kind: "proceed", prepend: null }) } }))
    .toMatchObject({ kind: "completed", text: "ok" })
})

// A getter can give another answer each time. The answer to the question that
// refuses a call always counts.
const answers = (key: string, values: unknown[], rest: object = {}) => {
  let reads = 0
  return Object.defineProperty({ ...rest }, key, {
    enumerable: true, get: () => values[Math.min(reads++, values.length - 1)],
  })
}

it("asks for each decision in turn", async () => {
  const execute = vi.fn(() => "ok")
  const reason = { reason: "review" }
  const asks = interceptor({ before: () => answers("kind", ["allow", "ask"], reason) })
  expect(await run(asks, { tool: { execute } })).toMatchObject(denied("review"))
  const rejects = { hooks: { beforeStep: () => answers("kind", ["proceed", "reject"], reason) } }
  expect(await run(rejects, { tool: { execute } })).toMatchObject({ kind: "error", text: undefined })
  expect(execute).not.toHaveBeenCalled()
})

it("reads the reason of an approval for each reader", async () => {
  const ask = (...reasons: unknown[]) => ({ name: "ask", before: () => answers("reason", reasons, { kind: "ask" }) })
  const execute = vi.fn(() => "ok")
  const judge = { name: "judge", permission: (_: unknown, reason: unknown) =>
    ({ decision: reason === "safe" ? "allow" : "deny", reason: `saw ${String(reason)}` }) }
  const pass = { ...ask("safe", "restricted"), permission: () => ({}) }
  expect(await run({ interceptors: [pass, judge] }, { tool: { execute } })).toMatchObject(denied("saw restricted"))
  expect(await run({ interceptors: [ask(5), judge] }, { tool: { execute } })).toMatchObject(denied("saw 5"))
  expect(await run({ interceptors: [ask("alone", "late")] }, { tool: { execute } })).toMatchObject(denied("alone"))
  const request = vi.fn(async () => "deny")
  const asked = { interceptors: [ask("first", "shown", "final")], approvals: { request } }
  expect(await run(asked, { tool: { execute } })).toMatchObject(denied("final"))
  expect(request).toHaveBeenCalledWith(expect.objectContaining({ reason: "shown" }), expect.anything())
  expect(execute).not.toHaveBeenCalled()
})

it("reads an approval for the lifecycle hooks too", async () => {
  const execute = vi.fn(() => "ok")
  const judge = { permission: (_: unknown, reason: unknown) =>
    ({ decision: reason === "safe" ? "allow" : "deny", reason: String(reason) }) }
  const reasons = { before: () => answers("reason", ["safe", "restricted"], { kind: "ask" }), ...judge }
  const quiet = { lifecycleHooks: { PreToolUse: [{ handler: () => undefined }] } }
  expect(await run({ ...quiet, ...interceptor(reasons) }, { tool: { execute } })).toMatchObject(denied("restricted"))
  const grant = { PermissionRequest: [{ handler: () => ({ decision: "allow" }) }] }
  const asking = { lifecycleHooks: { PreToolUse: [{ handler: () => ({ decision: "ask" }) }], ...grant } }
  const words = { before: () => answers("kind", ["ask", "deny", "ask"], { reason: "review" }) }
  expect(await run({ ...asking, ...interceptor(words) }, { tool: { execute } })).toMatchObject(denied("review"))
  const handler = vi.fn((_: unknown) => ({ decision: "deny", reason: "no" }))
  const empty = { lifecycleHooks: { PermissionRequest: [{ handler }] } }
  const nothing = { before: () => ({ kind: "ask", reason: null }) }
  expect(await run({ ...empty, ...interceptor(nothing) }, { tool: { execute } })).toMatchObject(denied("no"))
  expect(handler.mock.calls[0]?.[0]).toHaveProperty("reason", null)
  expect(execute).not.toHaveBeenCalled()
})

it("ends a run if a call fails without a text or a code", async () => {
  const hooks: [string, Record<string, Callback>][] = [
    ["message", { before: () => ({ kind: "deny", reason: "" }) }],
    ["message", { before: () => ({ kind: "ask", reason: "" }) }],
    ["message", { around: () => { throw new Error("") } }],
    ["code", { around: () => { throw Object.assign(new Error("offline"), { code: "" }) } }],
  ]
  for (const [field, hook] of hooks) {
    const message = expect.stringContaining(`error.${field} must be a non-empty string`)
    expect(await run(interceptor(hook))).toMatchObject({ error: { code: "AGENT_RUN_FAILED", message } })
  }
})

it("asks a review only if it refuses the arguments", async () => {
  const review = { get kind() { return reads++ === 0 ? "allow" : offline() } }
  const offline = () => { throw new Error("read again") }
  let reads = 0
  const before = vi.fn((): unknown => review).mockReturnValueOnce({ kind: "ask", reason: "review" })
  const permission = () => ({ decision: "allow", updatedArgs: { revised: true } })
  expect(await run(interceptor({ before, permission }))).toMatchObject({ kind: "completed", text: "ok" })
})

it("reads a permission after the review of the arguments that it replaced", async () => {
  const cases = [["allow", undefined, 0], [undefined, "allow", 1], ["allow", "allow", 1]] as const
  for (const [first, last, runs] of cases) {
    const execute = vi.fn(() => "ok")
    let decision: string | undefined = first
    const before = vi.fn(() => ({ kind: "allow" })).mockReturnValueOnce({ kind: "ask", reason: "review" } as never)
      .mockImplementationOnce(() => { decision = last; return { kind: "allow" } })
    const permission = () => ({ get decision() { return decision }, updatedArgs: { revised: true } })
    const result = await run(interceptor({ before, permission }), { tool: { execute } })
    expect(result).toMatchObject(runs ? { kind: "completed", text: "ok" } : denied("review"))
    expect(execute).toHaveBeenCalledTimes(runs)
  }
})

it("takes a message without an id from a step hook", async () => {
  const text = "Hint."
  const message = { role: "user", source: { kind: "app", producer: "test" }, content: [{ type: "text", text }] }
  const beforeStep = () => ({ kind: "proceed", messages: [message] })
  expect(await run({ hooks: { beforeStep } })).toMatchObject({ kind: "completed", text: "ok" })
})

it("reads a completion decision from the value that the hook returned", async () => {
  const message = createMessage({
    role: "user", source: { kind: "app", producer: "test" }, content: [{ type: "text", text: "More." }],
  })
  let calls = 0
  const beforeCompletion = () => calls++ === 0 ? inherit({ kind: "continue", messages: [message] }) : undefined
  expect(await run({ hooks: { beforeCompletion } })).toMatchObject({ kind: "completed" })
  expect(calls).toBe(2)
})

it("gives an outer hook the value of the inner hook", async () => {
  for (const value of [undefined, null, inherit({ kind: "deny", reason: "inner" })]) {
    const outer = {
      before: async (_: unknown, next: Callback) =>
        ({ kind: "deny", reason: await next() === value ? "same" : "other" }),
    }
    expect(await run({ interceptors: [outer, { before: () => value }] })).toMatchObject(denied("same"))
  }
  const pass = { before: (_: unknown, next: Callback) => next() }
  expect(await run({ interceptors: [pass, { before: () => undefined }] })).toMatchObject({
    error: { code: "AGENT_RUN_FAILED", message: "Cannot read properties of undefined (reading 'kind')" },
  })
})

it("settles a run when a callback rejects with an unreadable value", async () => {
  for (const key of ["before", "permission", "around", "after"]) {
    const ask = { before: () => ({ kind: "ask", reason: "review" }) }
    const hooks = { ...(key === "permission" ? ask : {}), [key]: () => Promise.reject(revoked()) }
    const { error, kind } = await run(interceptor(hooks)) as { error?: unknown; kind?: string }
    expect([key, error === undefined, kind]).toEqual([key, false, undefined])
  }
})

it("reports a user input broker that answers with undefined", async () => {
  const options = [{ label: "yes", description: "Yes." }, { label: "no", description: "No." }]
  const args = JSON.stringify({ questions: [{ id: "q", header: "Q", question: "Go?", options }] })
  const call = { call: "request_user_input", args, mode: "deep-human-in-loop" }
  expect(await run({ userInput: { request: async () => undefined } }, call)).toMatchObject({
    kind: "completed", text: expect.stringContaining("the user-input broker returned the response has no answers"),
  })
})
