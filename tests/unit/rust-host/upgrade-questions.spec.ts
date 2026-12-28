import { expect, it } from "vitest"
import { batch, call, fixture, report, settle } from "./upgrade-fixture"

const args = JSON.stringify({ questions: [{ id: "color", header: "Color", question: "Which?",
  options: ["Red", "Blue"].map(label => ({ label, description: label + " option" })) }] })

it.each(["basic", "deep", "deep-human-in-loop", "empty", "malformed", "abort", "throw"])(
  "records question handling and the run mode for %s", async name => {
    const mode = ["basic", "deep-human-in-loop"].includes(name) ? name : "deep"
    const input = new Map([["empty", "{}"], ["malformed", "{"]]).get(name) ?? args
    let asked = 0
    const f = await fixture({ runtime: true, def: { mode }, replies: [batch(call("a", "request_user_input", input))],
      session: { userInput: { async request() {
        asked++
        if (name === "throw") throw Error("ask")
        if (name === "abort") return "abort"
        return { answers: { color: { answers: ["Red"] } } }
      } } } })
    const r = await settle(f.run())
    await f.session.close()
    const invalid = ["basic", "empty", "malformed"].includes(name)
    const status = name === "throw" ? "error" : "success"
    const terminal = name === "abort" ? "aborted" : status
    expect(asked).toBe(invalid ? 0 : 1)
    expect(waits(f.records)).toBe(mode + (invalid ? "" : " start " + terminal) + " success")
    const counts = r.report.operationCounts["user-input"]
    expect(counts.total).toBe(asked)
    if (!invalid) expect(counts[terminal]).toBe(1)
    const errors: Record<string, string[]> = { basic: ["UNKNOWN_TOOL"], empty: ["INVALID_ARGUMENTS"],
      malformed: ["MALFORMED_ARGUMENTS"], throw: ["OPERATION_FAILED", "TOOL_FAILED"] }
    expect(r.report.errors.map(row => row.code)).toEqual(errors[name] ?? [])
  })

it.each([
  ["allow", "success", "success", undefined],
  ["deny", "success", "success TOOL_DENIED", undefined],
  ["abort", "aborted", "unknown TOOL_ABORTED TOOL_ABORTED OPERATION_TERMINAL_MISSING", "TOOL_ABORTED"],
  ["throw", "error",
    "unknown OPERATION_FAILED OPERATION_FAILED OPERATION_FAILED OPERATION_TERMINAL_MISSING", "AGENT_RUN_FAILED"],
] as const)("counts the approval wait for %s", async (decision, wait, rows, code) => {
  const f = await fixture({ runtime: true, replies: [batch()], session: {
    interceptors: [{ name: "i", before: () => ({ kind: "ask", reason: "check" }) }],
    approvals: { async request() {
      if (decision === "throw") throw Error("approval")
      return decision
    } },
  } })
  const r = await settle(f.run())
  await f.session.close()
  expect(report(r)).toBe(rows)
  expect("code" in r ? r.code : undefined).toBe(code)
  expect(r.report.operationCounts["user-input"][wait]).toBe(1)
  expect(waits(f.records)).toBe("basic start " + wait + (code ? " unknown" : " success"))
})

function waits(records: import("./upgrade-fixture").Observation[]) {
  return records.filter(e => e.name === "sdk.user.input.wait" || e.name === "sdk.agent.run")
    .map(e => e.data?.mode ?? e.data?.status ?? e.phase).join(" ")
}
