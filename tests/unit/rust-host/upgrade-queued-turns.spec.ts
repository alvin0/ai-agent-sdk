import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage, type GenerateOptions } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, fail, fixture } from "./upgrade-fixture"

const outputFormat = { type: "json_schema", name: "answer", schema: { type: "object",
  properties: { done: { type: "boolean" } }, required: ["done"], additionalProperties: false } } as const
const app = (text: string) => createUserMessage({ source: { kind: "app", producer: "review" },
  content: [{ type: "text", text }] })

function prompt(req: GenerateOptions) {
  const texts = req.messages.flatMap(m => m.content.flatMap(b => b.type === "text" &&
    ["steer", "review", "first", "second", "third", '{"done":true}'].includes(b.text) ? [b.text] : []))
  return { tools: (req.tools?.length ?? 0) > 0, choice: req.toolChoice ?? null,
    format: req.outputFormat?.type ?? null, texts }
}

async function queued(mode: "retry" | "continue" | "app" | "structured" | "gated") {
  let reviewed = false
  function onTurnEnd() {
    if (reviewed || mode === "gated") return
    reviewed = true
    return { kind: "continue", messages: [app("review")] }
  }
  const structured = mode === "structured" || mode === "gated"
  const hooks = mode === "retry" ? { onRequestError: () => "retry" } : { onTurnEnd }
  const json = answer('{"done":true}')
  const replies = structured ? [answer("first"), json, json, json] :
    [mode === "retry" ? fail(true) : answer("first"), answer("second"), answer("third")]
  const f = await fixture({ replies, slow: true, def: structured ? { outputFormat } : {},
    session: mode === "structured" ? {} : { hooks } })
  let sent = false
  function send() {
    if (sent) return
    sent = true
    f.session.inject(mode === "app" ? app("steer") : "steer")
  }
  if (mode === "retry") f.model.beforeChunk = send
  const stream = f.session.stream("hi")
  for await (const event of stream) {
    if (event.type === "text-delta") send()
  }
  await stream.result
  const stored = f.session.snapshot().history.entries.flatMap(({ event }) => event.kind === "user" ?
    event.message.content.flatMap(b => b.type === "text" && ["steer", "review"].includes(b.text) ? [b.text] : []) : [])
  return { requests: f.model.requests.map(prompt), stored }
}

async function stop(append: boolean) {
  let reviews = 0, stops = 0
  const history = new History()
  const hooks = { beforeCompletion() {
    if (append && !reviews++) history.append({ kind: "user", message: app("review") })
  } }
  const lifecycleHooks = { Stop: [{ handler() {
    stops++
    if (!append && stops === 1) return { decision: "block", reason: "" }
    return undefined
  } }] }
  const f = await fixture({ replies: [answer("first"), answer("second")], session: { hooks, history, lifecycleHooks } })
  await f.run()
  const messages = f.events.filter(e => e.type === "hook-system-message").length
  return { requests: f.model.requests.map(prompt), stops, messages }
}

async function sample() {
  return { retry: await queued("retry"), continued: await queued("continue"), app: await queued("app"),
    structured: await queued("structured"), gated: await queued("gated"),
    appended: await stop(true), empty: await stop(false) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("holds queued steering through intermediate retries, completion reviews and final answers", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "queued_turns.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
