// Reference: TypeScript 0.1.19. Keep the model-visible output and terminal text together.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  AGENT_CONTROL_TOOLS, History, UNCHANGED_ANSWER_MARKER, createTerminalRecoveryMessage,
} from "@alvin0/ai-agent-sdk-core/agent"
import { defineActionFusion, defineTool } from "@alvin0/ai-agent-sdk-core/tools"
import { answer, batch, call, fixture, round, say } from "./upgrade-fixture"

const marker = "<<deep-mode:answer-unchanged>>"
const submit = call("submit", "submit_result", JSON.stringify({ summary: "checked", evidence: ["notes"] }))

type Harness = Awaited<ReturnType<typeof fixture>>
function text(p: { type: string; text?: string }) {
  return p.type === "text" ? p.text : ""
}
function results(f: Harness) {
  return f.model.requests.flatMap(r => {
    const last = r.messages.findLastIndex(m => m.role === "assistant")
    return r.messages.slice(last + 1).flatMap(m => typeof m.content === "string" ? []
      : m.content.flatMap(b => b.type === "tool-result" ? [[b.toolCallId,
        b.content.map(text).join("")]] : []))
  })
}
async function inspect(f: Harness) {
  try {
    const r = await f.run("Check it")
    if (!("outcome" in r)) throw new Error("missing outcome")
    return { text: r.text, complete: r.outcome.completed, count: r.outcome.toolCalls, steps: f.model.requests.length,
      results: results(f) }
  } catch (error) {
    const e = error as Error & { code?: string }
    return { error: [e.code ?? null, e.message], steps: f.model.requests.length, results: results(f) }
  }
}
function last(mode: string) {
  if (mode === "partial") return round([say(marker.slice(0, 10))], "max-tokens")
  if (mode === "reason") return round([{ type: "reasoning", text: "ok" }, say(marker)])
  if (mode === "literal") return answer(marker + " text")
  if (mode === "suffix") return answer("new\n" + marker)
  return answer(marker)
}
async function completion(mode: string) {
  const actions: string[] = []
  const exempt = mode === "exempt" ? { completionExempt: true as const } : {}
  const progress = defineTool({ name: "progress", description: "Progress", parameters: { type: "object" },
    ...exempt, execute() { actions.push("progress"); return "reported" } })
  const check = mode === "exempt" || mode === "changed" ? batch(submit, call("p", "progress")) : batch(submit)
  const replies = [answer("draft"), check, last(mode), batch({ ...submit, id: "again" }), answer("final")]
  const def = { mode: "deep", tools: [progress], compaction: false, maxTurns: 6 }
  const f = await fixture({ def, replies })
  return { mode, ...await inspect(f), actions }
}

async function fusion(mode: string) {
  const log: unknown[] = []
  const child = (name: string) => defineTool({ name, description: name, parameters: { type: "object" },
    execute(value: unknown) { log.push([name, value]); return name === "test" ? 2 : 1 } })
  const task = defineActionFusion({
    name: "apply", description: "Edit and test", parameters: { type: "object" },
    steps: [
      { tool: "edit", arguments: () => ({ label: "first" }) },
      { tool: "test", arguments: (_, prior) => {
        log.push(["mapping", prior])
        if (mode === "mapping") throw new Error("bad map")
        return { previous: prior[0] ?? null }
      }, accept: value => {
        log.push(["check", value])
        if (mode === "predicate") throw new Error("bad check")
        return mode !== "reject"
      } },
    ],
  })
  const def = { mode: "basic", tools: [child("edit"), child("test"), task.tool],
    maxToolCalls: mode === "budget" ? 2 : 8 }
  const session = mode === "missing" ? {} : { experimentalPrograms: [task.grant] }
  const f = await fixture({ def, session, replies: [batch(call("x", "apply")), answer("ok")] })
  return { mode, ...await inspect(f), log }
}

async function sample() {
  const deep = [], actions = []
  for (const type of ["keep", "partial", "reason", "literal", "suffix", "changed", "exempt"]) {
    deep.push(await completion(type))
  }
  for (const type of ["ok", "reject", "mapping", "predicate", "budget", "missing"]) actions.push(await fusion(type))
  return { deep, actions }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("keeps the submitted draft, distinguishes reporting siblings and executes action fusion", async () => {
  expect(await sample()).toEqual(JSON.parse(readFileSync(join(dirname(parity), "deep_submission.json"), "utf8")))
})

it("keeps the recovery outside the conversation until the caller appends it", () => {
  expect(AGENT_CONTROL_TOOLS).toEqual({ complete: "submit_result", requestUserInput: "request_user_input" })
  expect(UNCHANGED_ANSWER_MARKER).toBe(marker)
  const history = new History()
  const response = createTerminalRecoveryMessage({ history, text: marker, reason: { kind: "completed" } })
  const turns = JSON.parse(readFileSync(join(dirname(parity), "turn_hook_controls.json"), "utf8")) as
    { log: unknown[][] }[]
  const fallback = turns.flatMap(turn => turn.log)
    .find(row => row[0] === "recover" && Array.isArray(row[3]) && !row[3].length)
  expect(response.content).toEqual([{ type: "text", text: fallback?.[2], phase: "final-answer" }])
  const other = createTerminalRecoveryMessage({ history, text: "a", reason: { kind: "max-tokens" },
    format: () => "restored" })
  expect(other.content[0]?.text).toBe("restored")
  expect(other.id).not.toBe(response.id)
  expect(history.entries()).toHaveLength(0)
})
