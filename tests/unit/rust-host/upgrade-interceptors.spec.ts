import { expect, it } from "vitest"
import { batch, fixture, report, say, tool } from "./upgrade-fixture"

const broken = tool(() => { throw TypeError("broke") })
const plain = say("Error: broke")
const failure = { isError: true, error: { message: "broke", code: "TOOL_FAILED" }, content: [plain] }
type Next = () => Promise<typeof failure>
const custom = (e: { code: string; message: string }) => e.code + "/" + e.message

it.each([
  ["default", undefined, "[TOOL_FAILED] broke"], ["disabled", false, "Error: broke"],
  ["custom", custom, "TOOL_FAILED/broke"],
] as const)("shows both interceptors plain failure text before %s rendering", async (_, toolErrorRendering, text) => {
  const seen: unknown[] = []
  const interceptor = {
    name: "audit",
    async around(_: unknown, next: Next) {
      const result = await next()
      seen.push(result)
      return { ...result }
    },
    after(_: unknown, result: unknown, next: Next) {
      seen.push(result)
      return next()
    },
  }
  const f = await fixture({ def: { tools: [broken] }, replies: [batch()],
    session: { toolErrorRendering, interceptors: [interceptor] } })
  const r = await f.run()
  expect(seen).toEqual([failure, failure])
  const content = [say(text)]
  expect(f.events.find(e => e.type === "tool-result")?.result).toEqual({ ...failure, content })
  expect(f.model.requests[1]?.messages.at(-1)?.content).toEqual([
    { type: "tool-result", toolCallId: "a", isError: true, content },
  ])
  expect(report(r, "tool")).toBe("success TOOL_FAILED tool=total1,error1")
})

it.each([
  ["replacement", [say("see policy 7")]], ["additional block", [plain, say("more")]], ["empty list", []],
] as const)("keeps the interceptor's %s when committing an error", async (_, content) => {
  const seen: unknown[] = []
  const interceptor = {
    name: "policy",
    async around(_: unknown, next: Next) { return { ...await next(), content } },
    after(_: unknown, r: unknown, next: Next) { seen.push(r); return next() },
  }
  const f = await fixture({ def: { tools: [broken] }, replies: [batch()],
    session: { toolErrorRendering: custom, interceptors: [interceptor] } })
  await f.run()
  expect(seen).toEqual([{ ...failure, content }])
  expect(f.events.find(e => e.type === "tool-result")?.result).toEqual({ ...failure, content })
})

it("renders an amended error code at commit", async () => {
  const around = async (_: unknown, next: Next) => {
    const r = await next()
    return { ...r, error: { ...r.error, code: "OTHER" } }
  }
  const f = await fixture({ def: { tools: [broken] }, replies: [batch()],
    session: { interceptors: [{ name: "rename", around }] } })
  expect(report(await f.run())).toBe("success OTHER")
  expect(f.events.find(e => e.type === "tool-result")?.result).toEqual({
    isError: true, error: { message: "broke", code: "OTHER" }, content: [say("[OTHER] broke")],
  })
})

it.each([["failure", broken, "error"], ["success", tool(), "value"]] as const)(
  "enumerates the result of %s with %s before content", async (_, t, key) => {
    const keys: string[][] = []
    const after = (_: unknown, r: object, next: Next) => { keys.push(Object.keys(r)); return next() }
    const f = await fixture({ def: { tools: [t] }, replies: [batch()],
      session: { interceptors: [{ name: "keys", after }] } })
    await f.run()
    keys.push(Object.keys(f.events.find(e => e.type === "tool-result")?.result ?? {}))
    const expected = ["isError", key, "content"]
    expect(keys).toEqual([expected, expected])
  })
