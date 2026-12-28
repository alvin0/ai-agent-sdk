import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { batch, fixture, memory, rejected, report, skills } from "./upgrade-fixture"

it("rejects a required memory load before starting a turn", async () => {
  const f = await fixture({ runtime: true, session: { memory: memory("load") } })
  const e = await rejected(f.run())
  expect(report(e, "memory")).toBe("error MEMORY_LOAD_FAILED memory=total1,error1")
  expect(e.report.operationCounts.turn.total).toBe(0)
  expect(f.types()).toBe("error")
  expect(f.model.requests).toEqual([])
})

it("emits nothing when the skill provider fails to list skills", async () => {
  const f = await fixture({ def: { skills: skills() } })
  const e = await rejected(f.run())
  expect(e.message).toBe("list")
  expect(report(e, "skill")).toBe("error OPERATION_FAILED OPERATION_FAILED skill=total1,error1")
  expect(f.events).toEqual([])
})

it.each([{ role: "assistant", content: [] }, 5])("rejects invalid input %j without events", async input => {
  const f = await fixture()
  const e = await rejected(f.run(input))
  expect(e.message).toBe("agent input message must have role user")
  expect(report(e, "skill", "memory", "turn")).toBe("error OPERATION_FAILED skill=total1,success1")
  expect(f.events).toEqual([])
})

it.each(["image", "document"] as const)("strict %s policy refuses before the first turn", async type => {
  const f = await fixture()
  const data = "iVBORw0KGgo="
  const block = type === "image" ? { type, source: { kind: "base64", mediaType: "image/png", data } } as const
    : { type, source: { kind: "base64", mediaType: "application/pdf", data } } as const
  const input = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "see" }, block] })
  const e = await rejected(f.run(input, { [type + "Policy"]: "strict" }))
  expect(e.message).toBe("model test does not support required " + type + " input")
  expect(report(e, "turn")).toBe("error UNSUPPORTED_" + type.toUpperCase() + "_INPUT")
  expect(f.events).toEqual([])
})

it.each([
  ["maxEntries", { maxEntries: 2 }, "history reached its 2-entry limit"],
  ["maxEntryBytes", { maxEntryBytes: 32 }, "history entry exceeds the 32-byte limit"],
  ["maxBytes", { maxBytes: 600, maxEntryBytes: 600 }, "history reached its 600-byte limit"],
] as const)("full history at %s reports a single RangeError before the turn", async (name, historyLimits, message) => {
  const f = await fixture({ session: { historyLimits } })
  if (name !== "maxEntryBytes") await f.run()
  f.events.length = 0
  const e = await rejected(f.run("more"))
  expect(e.cause).toBeInstanceOf(RangeError)
  expect(e.message).toBe(message)
  expect(report(e, "turn", "model-call", "tool")).toBe("error OPERATION_FAILED")
  expect(f.events).toEqual([])
})

it.each([1, 3])("reports failed publication when history fills at %i entries inside the turn", async maxEntries => {
  const f = await fixture({ session: { historyLimits: { maxEntries } }, replies: [batch()] })
  const e = await rejected(f.run())
  const message = "history reached its " + String(maxEntries) + "-entry limit"
  expect(e.cause).toBeInstanceOf(RangeError)
  expect(e.message).toBe(message)
  const tool = maxEntries === 3
  expect(e.report.errors.map(row => row.code)).toEqual([
    ...tool ? ["TOOL_FAILED"] : [], "OPERATION_FAILED", "OPERATION_FAILED",
  ])
  expect(e.report.operationCounts.turn.error).toBe(1)
  expect(e.report.operationCounts["model-call"].success).toBe(1)
  expect(e.report.operationCounts.tool.error).toBe(tool ? 1 : 0)
  if (tool) expect(f.events.at(-2)).toMatchObject({ type: "span-end", status: "error",
    error: { type: "ToolPublicationError", code: "TOOL_FAILED", message } })
})

it.each([
  ["missing id", { role: "user", content: [] }, TypeError,
    "history entry 1 user.message.id must be a non-empty string"],
  ["number", 7, TypeError, "agent input message must have role user"],
  ["large", "hello ".repeat(50), RangeError, "history entry exceeds the 230-byte limit"],
] as const)("inject rejects %s input directly", async (_, input, kind, message) => {
  const f = await fixture({ session: { historyLimits: { maxEntryBytes: 230 } } })
  const e = await rejected(Promise.resolve().then(() => f.session.inject(input as string)))
  expect(e).toBeInstanceOf(kind)
  expect(e.message).toBe(message)
})
