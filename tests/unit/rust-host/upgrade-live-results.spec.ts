import { inspect } from "node:util"
import { expect, it } from "vitest"
import { ToolError, type ToolInterceptor } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, fixture, say, tool } from "./upgrade-fixture"

interface Editable {
  content: { text: string }[]
  error?: { message: string; details?: object }
  value?: { secret?: string | undefined }
  meta: { reviewed?: number }
  extra?: string
  concludesTurn?: boolean
}

async function reviewed(kind: string) {
  let original: unknown
  const seen: unknown[] = []
  const policy: ToolInterceptor = {
    name: "redactor",
    async around(_, next) {
      const r = await next()
      original = r
      const edit = r as unknown as Editable
      edit.extra = "application"
      if (edit.error) edit.error.details = { app: 1 }
      return r
    },
    async after(_, result, next) {
      seen.push(result === original)
      const r = result as unknown as Editable
      r.meta.reviewed = 1
      if (r.value) r.value.secret = undefined
      if (r.error) r.error.message = "hidden"
      const decision = await next()
      r.content[0]!.text = "[redacted]"
      r.content.push(say("more"))
      if (kind === "conclude") r.concludesTurn = true
      return decision
    },
  }
  const second: ToolInterceptor = {
    name: "second",
    async after(_, result, next) {
      seen.push(result === original, (result as unknown as Editable).extra)
      return next()
    },
  }
  const t = { ...tool(), meta: () => ({}), execute() {
    if (kind === "error") throw Error("secret")
    return { secret: "raw" }
  } }
  const f = await fixture({ replies: [batch()], def: { tools: [t] }, session: { interceptors: [policy, second] } })
  await f.run()
  const event = f.events.find(e => e.type === "tool-result")?.result
  if (!("history" in f.session)) throw Error("missing session")
  const row = f.session.history.entries().find(e => e.event.kind === "tool-result")?.event
  return [seen, event, row?.kind === "tool-result" && row.result, f.model.requests.at(1)?.messages?.at(-1)?.content]
}

it("publishes the final reviewed result", async () => {
  const answers = []
  for (const kind of ["success", "error", "conclude"]) answers.push(await reviewed(kind))
  expect(inspect(answers, { depth: null, sorted: true, compact: true, breakLength: 95 })
    .replace(/(.{100})/g, "$1\n")).toMatchInlineSnapshot(`
      "[ [ [ true, true, 'application' ],
          { content: [ { text: '[redacted]', type: 'text' }, { text: 'more', type: 'text' } ],
            extra: 'application',
            isError: false,
            meta: { reviewed: 1 },
            value: { secret: undefined } },
          { content: [ { text: '[redacted]', type: 'text' }, { text: 'more', type: 'text' } ],
            extra: 'application',
            isError: false,
            meta: { reviewed: 1 },
            value: { secret: undefined } },
          [ { content: [ { text: '[redacted]', type: 'text' }, { text: 'more', type: 'text' } ],
              isError: false,
              toolCallId: 'a',
              type: 'tool-result' } ] ],
        [ [ false, false, 'application' ],
          { content: [ { text: '[redacted]', type: 'text' }, { text: 'more', type: 'text' } ],
            error: { code: 'TOOL_FAILED', details: { app: 1 }, message: 'hidden' },
            extra: 'application',
            isError: true,
            meta: { reviewed: 1 } },
          { content: [ { text: '[redacted]', type: 'text' }, { text: 'more', type: 'text' } ],
            error: { code: 'TOOL_FAILED', details: { app: 1 }, message: 'hidden' },
            extra: 'application',
            isError: true,
            meta: { reviewed: 1 } },
          [ { content: [ { text: '[redacted]', type: 'text' }, { text: 'more', type: 'text' } ],
              isError: true,
              toolCallId: 'a',
              type: 'tool-result' } ] ],
        [ [ true, true, 'application' ],
          { concludesTurn: true,
            content: [ { text: '[redacted]', type: 'text' }, { text: 'more', type: 'text' } ],
            extra: 'application',
            isError: false,
            meta: { reviewed: 1 },
            value: { secret: undefined } },
          { concludesTurn: true,
            content: [ { text: '[redacted]', type: 'text' }, { text: 'more', type: 'text' } ],
            extra: 'application',
            isError: false,
            meta: { reviewed: 1 },
            value: { secret: undefined } },
          undefined ] ]"
    `)
})

it("checks invalid edits when adding the reviewed result to history", async () => {
  const interceptor: ToolInterceptor = {
    name: "invalid",
    async after(_, result, next) {
      Object.assign(result, { additionalContext: "bad" })
      return next()
    },
  }
  const f = await fixture({ replies: [batch()], session: { interceptors: [interceptor] } })
  await expect(f.run()).rejects.toThrowErrorMatchingInlineSnapshot(
    `[AgentRunError: history entry 4 tool-result.result.additionalContext must be an array]`)
})

it("keeps metadata on refused return values and renders fatal errors", async () => {
  const answers: unknown[] = []
  for (const fatal of [false, true]) {
    const invalid = { ...tool(), execute() {
      if (fatal) throw ToolError.fatal("hard", "HARD")
      return new Date(0)
    }, meta: (value: unknown) => ({ missing: value === undefined }) }
    const f = await fixture({ replies: [batch()], def: { tools: [invalid] },
      session: { toolErrorRendering: (error: Error) => "custom " + error.message } })
    try { await f.run() } catch (error) { answers.push((error as Error).message) }
    answers.push(f.events.find(e => e.type === "tool-result")?.result)
  }
  expect(inspect(answers, { depth: null, sorted: true, compact: true, breakLength: 95 })
    .replace(/(.{100})/g, "$1\n")).toMatchInlineSnapshot(`
      "[ { content:
           [ { text:
                'custom tool "t" returned a value that is not lossless JSON; return plain objects, arrays,
       strings, finite numbers, booleans, or null',
               type: 'text' } ],
          error:
           { code: 'INVALID_TOOL_RESULT',
             message:
              'tool "t" returned a value that is not lossless JSON; return plain objects, arrays, strings,
       finite numbers, booleans, or null' },
          isError: true,
          meta: { missing: true } },
        'hard',
        { content: [ { text: 'custom hard', type: 'text' } ],
          error: { code: 'HARD', message: 'hard' },
          isError: true } ]"
    `)
})

it("allows edits to a completion candidate and the final outcome", async () => {
  const heard: string[] = []
  const hooks = {
    beforeCompletion({ outcome }: { outcome: { text: string } }) {
      heard.push(outcome.text)
      outcome.text = "candidate"
    },
    onTurnEnd({ outcome }: { outcome: { text: string } }) {
      heard.push(outcome.text)
      outcome.text = "edited"
    },
  }
  const f = await fixture({ session: { hooks } })
  const result = await f.run()
  if (!("outcome" in result)) throw Error("missing outcome")
  expect([heard, result.text, result.outcome.text]).toMatchInlineSnapshot(`
    [
      [
        "ok",
        "ok",
      ],
      "edited",
      "edited",
    ]
  `)
})
