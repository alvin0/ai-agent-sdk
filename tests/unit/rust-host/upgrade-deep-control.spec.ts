import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ToolCallId } from "@alvin0/ai-agent-sdk-core"
import { createUserInputBroker } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fixture } from "./upgrade-fixture"

const question = {
  header: "Color", question: "Which?", id: "color",
  options: ["Red", "Blue"].map(label => ({ label, description: label + " option" })),
}
const completion = batch(call("submit", "submit_result", JSON.stringify({ summary: "done", evidence: ["checked"] })))
const ask = JSON.stringify({ questions: [question] })

function broker(kind: string, log: unknown[]) {
  if (kind === "deep" || kind === "missing") return {}
  return {
    userInput: {
      async request(value: unknown) {
        log.push(value)
        if (kind === "abort") return "abort"
        if (kind === "timeout") return new Promise(() => {})
        return { answers: { color: { answers: [kind === "free" ? "purple" : "Red"] } } }
      },
    },
  }
}

function setup(kind: string, log: unknown[]) {
  const deep = ["missing", "interactive"].includes(kind) ? "deep-human-in-loop" : "deep"
  const mode = kind === "basic" ? kind : deep
  const callArgs = kind === "broken" ? "{" : ask
  const args = kind === "invalid" ? "{}" : callArgs
  const commentary = ["off", "concise"].includes(kind) ? kind : "auto"
  const prompt = batch(call("question", "request_user_input", args))
  const replies = [completion, answer("done")]
  if (kind !== "deep") replies.unshift(prompt)
  const runtimeLimits = kind === "timeout" ? { userInputTimeoutMs: 20 } : {}
  return fixture({ def: { mode, commentary, tools: [] }, session: { ...broker(kind, log), runtimeLimits }, replies })
}

async function run(kind: string) {
  const log: unknown[] = []
  let outcome: unknown
  let f
  try {
    f = await setup(kind, log)
    outcome = (await f.run()).text
  } catch (error) {
    const e = error as Error & { code?: string }
    outcome = [e.code ?? null, e.message]
  }
  const rows = f?.model.requests ?? []
  const model = rows.map(r => ({ tools: r.tools?.map(t => t.name) ?? [], system: r.system,
    messages: r.messages.map(m => [m.role, m.content]) }))
  return { kind, log, outcome, model }
}

async function interactive() {
  const inbox = createUserInputBroker({ maxPending: 1 })
  const opened: string[] = []
  const make = (id: string) => ({
    requestId: ToolCallId(id), callId: ToolCallId(id), turn: 1, step: 2, isBlocking: true as const,
    questions: [{ ...question, allowFreeForm: true as const }],
  })
  const unsubscribe = inbox.onRequest(item => { opened.push(item.requestId) })
  const pending = inbox.request(make("first"))
  const duplicate = await inbox.request(make("first")).catch((error: Error) => error.message)
  const full = await inbox.request(make("second")).catch((error: Error) => error.message)
  const key = ToolCallId("first")
  const malformed = inbox.resolve(key, { answers: {} })
  const open = inbox.pending().map(item => item.requestId)
  const answer = { answers: { color: { answers: ["Blue"] } } }
  const sent = inbox.resolve(key, answer)
  const again = inbox.resolve(key, answer)
  unsubscribe()
  const last = inbox.request(make("last"))
  inbox.abortAll()
  return { kind: "queue", opened, duplicate, full, malformed, open, sent, again,
    reply: await pending, last: await last }
}

async function exercise() {
  const rows = []
  const cases = ["basic", "deep", "missing", "ask", "interactive", "free", "invalid", "broken", "abort", "timeout"]
  for (const kind of [...cases, "concise", "off"]) {
    rows.push(await run(kind))
  }
  return [...rows, await interactive()]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "deep_control.json"), "utf8"))
it("shares deep-mode prompts, clarification arguments and finalization", async () => {
  expect(await exercise()).toEqual(expected)
})
