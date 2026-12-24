import { expect, it } from "vitest"
import { defineTool, experimentalNestedToolPort } from "../../../packages/core/src/agent/index.ts"
import { run, thrown, type Callback } from "./callback-fixture.ts"

// The SDK reads a hook answer only when it uses the answer, and only once.
// The expected results come from the TypeScript implementation.
const unreadable = () => { throw new Error("This field must stay unread.") }

it("reads the decision of the outermost hook only", async () => {
  const kinds = ["deny", "allow"]
  const inner = { before: () => ({ get kind() { return kinds.shift() }, reason: "first" }) }
  const pass = { before: (_: unknown, next: Callback) => next() }
  expect(await run({ interceptors: [pass, inner] })).toMatchObject({ text: "[TOOL_DENIED] first" })
  expect(kinds).toEqual(["allow"])

  const broken = { before: () => ({ kind: "deny", get reason() { return unreadable() } }) }
  const replace = { before: async (_: unknown, next: Callback) => { await next(); return { kind: "allow" } } }
  expect(await run({ interceptors: [replace, broken] })).toMatchObject({ kind: "completed", text: "ok" })
})

it("retries a failed request only for the string retry", async () => {
  const chunk = () => { throw thrown }
  const cases = [["retry", 2, "completed"], [{ toJSON: () => "retry" }, 1, "error"], [Object("retry"), 1, "error"]]
  for (const [answer, attempts, kind] of cases) {
    let calls = 0
    const onRequestError = () => { calls++; return answer }
    const result = await run({ hooks: { onRequestError } }, { chunk })
    expect(result).toMatchObject({ attempts, kind })
    expect(calls).toBe(1)
  }
})

it("does not read the messages of a hook that cannot continue the turn", async () => {
  const seen: unknown[] = []
  const onTurnEnd = ({ canContinue }: { canContinue: boolean }) => {
    seen.push(canContinue)
    return { kind: "continue", get messages() { return unreadable() } }
  }
  const beforeStep = () => ({ kind: "reject", reason: "stop" })
  expect(await run({ hooks: { beforeStep, onTurnEnd } })).toMatchObject({ kind: "error" })
  expect(seen).toEqual([false])
  expect(await run({ hooks: { onTurnEnd } })).toHaveProperty("error")
  expect(seen).toEqual([false, true])
})

it("shows the arguments of a child call in its span", async () => {
  const program = defineTool({
    name: "program", description: "Run.", parameters: { type: "object" }, async execute(_args, context) {
      await experimentalNestedToolPort(context)?.call("check", { note: "one line\nand more", n: 1 })
      return "done"
    },
  })
  const { starts } = await run({ experimentalPrograms: [{ tool: "program", allow: ["check"], maxCalls: 2 }] },
    { call: "program", tools: [program] })
  expect(starts.find(event => event.attributes?.["sdk.tool.parent_call_id"] === "call")).toMatchObject({
    name: "execute_tool check", input: JSON.stringify({ note: "one line\nand more", n: 1 }),
  })
})
