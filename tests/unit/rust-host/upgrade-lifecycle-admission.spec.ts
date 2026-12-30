import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { fixture } from "./upgrade-fixture"

interface Input {
  source?: string
  prompt?: string
  lastAssistantMessage?: string
}

function registrations(kind: string, callbacks: string[]) {
  return {
    SessionStart: [
      { matcher: "resume", handler: () => { callbacks.push("miss") } },
      { matcher: "resume|startup", handler: (event: Input) => {
        callbacks.push("start:" + event.source)
        return { systemMessage: "ready" }
      } },
    ],
    UserPromptSubmit: [
      { handler: async (event: Input) => {
        callbacks.push("first:" + event.prompt)
        await Promise.resolve()
        return { systemMessage: "first", updatedPrompt: "clean" }
      } },
      { handler: (event: Input) => {
        callbacks.push("second:" + event.prompt)
        return decision(kind)
      }, timeoutMs: 40, onFailure: kind.endsWith("block") ? "block" : "ignore" },
    ],
    Stop: [{ handler: (event: Input) => {
      callbacks.push("stop:" + event.lastAssistantMessage)
      return kind === "stop" ? { continue: false, stopReason: "halt" } : { systemMessage: "done" }
    } }],
  }
}

function decision(kind: string) {
  if (kind.startsWith("timeout")) return new Promise(() => {})
  if (kind.startsWith("throw")) throw new Error("rejected")
  if (kind === "deny") return { decision: "block", reason: "no" }
  if (kind === "conflict") return { updatedPrompt: "changed" }
  return { systemMessage: "second" }
}

async function scenario(kind: string) {
  const callbacks: string[] = []
  const messages: unknown[] = []
  const f = await fixture({ session: { lifecycleHooks: registrations(kind, callbacks) },
    event: event => {
      if (event.type === "hook-system-message" && "message" in event) messages.push(event.message)
    } })
  const result = await f.run().then(reply => ({ text: reply.text }), (err: Error) => ({ error: err.message }))
  const prompts = f.model.requests.flatMap(req => req.messages.filter(msg => msg.role === "user")
    .flatMap(msg => msg.content.flatMap(block => block.type === "text" ? [block.text] : [])))
  return { kind, callbacks, messages, prompts, ...result }
}

async function exercise() {
  const results = []
  for (const kind of ["pass", "deny", "conflict", "throw", "throw-block", "timeout", "timeout-block", "stop"]) {
    results.push(await scenario(kind))
  }
  return results
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "lifecycle_admission.json"), "utf8"))
it("matches and resolves lifecycle handlers in registration order", async () => {
  expect(await exercise()).toEqual(expected)
})
