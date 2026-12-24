import { expect, it } from "vitest"
import type { JsonValue } from "../../../packages/core/src/index.ts"
import {
  AgentRunError, defineTool, experimentalNestedToolPort, ToolError,
} from "../../../packages/core/src/agent/index.ts"
import { cyclic, interceptor, run, thrown, type Callback, type Options } from "./callback-fixture.ts"

// User code can return or throw any value. The expected results come from the
// TypeScript implementation that the Rust engine replaced.

/** A program tool calls "check" once. The reply is what the program reads. */
async function runChild(child: Options, options: Options = {}) {
  let reply: unknown
  const program = defineTool({
    name: "program", description: "Program.", parameters: { type: "object" },
    async execute(_, context) {
      reply = await experimentalNestedToolPort(context)?.call("check", {})
      return JSON.stringify(reply) as JsonValue
    },
  })
  const result = await run({ experimentalPrograms: [{ tool: "program", allow: ["check"], maxCalls: 2 }], ...options },
    { tool: child, call: "program", tools: [program] })
  return { ...result, reply }
}
const onCheck = (key: string, callback: Callback) => interceptor({
  [key]: (...values: [{ toolName: string }, ...unknown[]]) =>
    values[0].toolName === "check" ? callback() : (values.at(-1) as Callback)(),
})

it("gives a program the value of a child whose content is unusable", async () => {
  const value = { ok: true, value: "ok", schema: "unchecked" }
  const unavailable = { ok: false, code: "STRUCTURED_OUTPUT_UNAVAILABLE" }
  expect(await runChild({ render: () => 42 })).toMatchObject({ kind: "completed", reply: value })
  expect(await runChild({}, onCheck("around", () => 42))).toMatchObject({ kind: "completed", reply: unavailable })
  for (const content of [undefined, [null]]) {
    const after = onCheck("after", () => ({ kind: "replace", content }))
    expect(await runChild({}, after)).toMatchObject({ kind: "completed", reply: unavailable })
  }
})

it("stops a program when a child result cannot be detached", async () => {
  const message = "tool result could not be detached as lossless structured data"
  const result = await runChild({ render: () => 10n })
  expect(result).toMatchObject({
    error: { code: "INVALID_TOOL_RESULT", message }, text: `[INVALID_TOOL_RESULT] ${message}`,
    reply: { ok: false, code: "INVALID_TOOL_RESULT", message },
  })
})

it("ends the span of a failed child with its tool error", async () => {
  const { reply, spans } = await runChild({ execute() { throw thrown } })
  expect(reply).toEqual({ ok: false, code: "TOOL_FAILED", message: "offline" })
  expect(spans.filter(span => span.status === "error")).toMatchObject([
    { error: { type: "ToolError", code: "TOOL_FAILED", message: "offline" } },
  ])
})

it("names a failed lifecycle hook by its id or its position", async () => {
  const handler = () => { throw thrown }
  const hooks = (event: string, id?: string) => ({
    lifecycleHooks: { [event]: [{ handler, onFailure: "block", ...(id === undefined ? {} : { id }) }] },
  })
  expect(await run(hooks("PreToolUse"))).toMatchObject({ text: "[TOOL_DENIED] hook PreToolUse#0 failed" })
  expect(await run(hooks("PreToolUse", "audit"))).toMatchObject({ text: "[TOOL_DENIED] hook audit failed" })
  expect(await run(hooks("PostToolBatch"))).toMatchObject({
    error: { code: "LIFECYCLE_HOOK_STOP", message: "hook PostToolBatch#0 failed" },
  })
})

it("reports a refused prompt with its cause", async () => {
  const { error } = await run({
    lifecycleHooks: { UserPromptSubmit: [{ handler: () => ({ decision: "block", reason: "not now" }) }] },
  }) as { error: AgentRunError }
  expect(error).toBeInstanceOf(AgentRunError)
  expect(error).toMatchObject({ code: "LIFECYCLE_HOOK_STOP", message: "not now", cause: { message: "not now" } })
})

it("keeps the disposition of an error from the user input broker", async () => {
  const options = [{ label: "yes", description: "Yes." }, { label: "no", description: "No." }]
  const args = JSON.stringify({ questions: [{ id: "q", header: "Q", question: "Go?", options }] })
  const call = { call: "request_user_input", args, mode: "deep-human-in-loop" }
  const fatal = ToolError.fatal("broker closed", "BROKER_CLOSED")
  const stopped = await run({ userInput: { request() { throw fatal } } }, call)
  expect(stopped).toMatchObject({
    error: { code: "BROKER_CLOSED", message: "broker closed" }, text: "[BROKER_CLOSED] broker closed",
  })
  expect(stopped).toHaveProperty("error.cause", fatal)
  expect(await run({ userInput: { request() { throw thrown } } }, call)).toMatchObject({
    kind: "completed", text: "[TOOL_FAILED] offline",
  })
  const bare = { then(_: unknown, reject: (cause: unknown) => void) { reject(thrown) } }
  expect(await run({ userInput: { request: () => bare } }, call)).toMatchObject({
    kind: "completed", text: "[TOOL_FAILED] pending.catch is not a function",
  })
  const closed = Object.assign(Promise.resolve({}), { catch() { throw thrown } })
  expect(await run({ userInput: { request: () => closed } }, call)).toMatchObject({
    kind: "completed", text: "[TOOL_FAILED] offline",
  })
})

it("ends the run of a program with a tool error that keeps what a hook threw", async () => {
  const plain = new Error("plain")
  for (const key of ["before", "around", "after"]) {
    for (const [value, code] of [[thrown, "HOST_OFFLINE"], [plain, "TOOL_FAILED"]] as const) {
      const { reply, error } = await runChild({}, onCheck(key, () => { throw value })) as never as {
        reply: unknown; error: AgentRunError
      }
      expect(reply).toEqual({ ok: false, code, message: value.message })
      expect(error).toMatchObject({ code, message: value.message })
      expect(error.cause).toBeInstanceOf(ToolError)
      expect(error.cause).toMatchObject({ code, disposition: "fatal" })
      expect((error.cause as Error).cause).toBe(value)
    }
  }
})

it("refuses metadata of a failed tool that cannot be detached", async () => {
  const execute = () => { throw thrown }
  for (const meta of [() => 10n, cyclic]) {
    expect(await run({}, { tool: { execute, meta } })).toMatchObject({
      error: { code: "INVALID_TOOL_RESULT" },
      text: "[INVALID_TOOL_RESULT] tool result could not be detached as lossless structured data",
    })
  }
})

it("removes a context section only for undefined", async () => {
  const section = (resolve: Callback) => ({ contextSections: [{ id: "one", resolve }] })
  expect(await run(section(() => undefined))).toMatchObject({ kind: "completed", text: "ok" })
  expect(await run(section(() => null))).toMatchObject({
    error: { code: "AGENT_RUN_FAILED", message: "Cannot read properties of null (reading 'revision')" },
  })
})

it.each([
  ["a BigInt", () => 10n], ["a cyclic object", cyclic],
])("ignores %s where JSON refuses it", async (_, value) => {
  for (const options of [
    interceptor({ before: value }), { hooks: { beforeStep: value } }, { hooks: { onTurnEnd: value } },
    { hooks: { beforeCompletion: value } },
  ]) expect(await run(options)).toMatchObject({ kind: "completed", text: "ok" })
  const { kind, spans } = await run({}, { chunk: value }) as Awaited<ReturnType<typeof run>> & { kind?: string }
  expect(kind).toBe("error")
  expect(spans[0]).toMatchObject({ error: { type: "ModelError", code: "INVALID_MODEL_STREAM" } })
})
