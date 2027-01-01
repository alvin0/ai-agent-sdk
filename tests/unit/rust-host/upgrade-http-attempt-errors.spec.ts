import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { HttpModelAdapter, type HttpConnection, type SseEvent } from "@alvin0/ai-agent-sdk-provider-http"
import { createTextMessage, resolveRetryPolicy } from "@alvin0/ai-agent-sdk-core"
import { openAiAdapter } from "@alvin0/ai-agent-sdk-provider-openai"

function chain(error: unknown) {
  const details = []
  while (error instanceof Error && details.length < 5) {
    const { name, message, cause } = error
    const failure = Reflect.get(error, "failure")
    details.push({ name, message: message.slice(0, 90), length: message.length,
      code: Reflect.get(error, "code") ?? null, status: failure?.status ?? null, id: failure?.requestId ?? null })
    error = cause
  }
  return details
}

class Custom extends HttpModelAdapter {
  protected readonly displayName = "Custom"
  constructor(private readonly send: typeof fetch) { super() }
  protected async connect(): Promise<HttpConnection> {
    return {
      baseUrl: "https://invalid.example", headers: {}, streamIdleTimeoutMs: 1000, defaultMaxTokens: 100,
      models: [{ id: "gpt-6-luna" }], retryPolicy: resolveRetryPolicy(undefined, "custom"), fetch: this.send,
    }
  }
  protected endpointPath() { return "/stream" }
  protected buildBody() { return {} }
  protected async *translate(events: AsyncIterable<SseEvent>) {
    for await (const _ of events) yield { type: "finish", reason: { kind: "stop" } } as const
  }
}

async function collect(status: number, message: string, followed = false, custom = false) {
  const ends: unknown[] = []
  let cancelled = 0
  const send = async () => {
    const headers = { "x-request-id": "r1" }
    if (message) {
      const error = { message, type: "invalid_request_error", code: "bad" }
      return Response.json({ error }, { status, headers })
    }
    const stream = new ReadableStream({ cancel() {
      cancelled++
      response.headers.delete("x-request-id")
    } })
    const response = new Response(stream, { status, headers: { ...headers, location: "https://peer.invalid" } })
    if (followed) Object.defineProperty(response, "redirected", { value: true })
    return response
  }
  const adapter = custom ? new Custom(send) : openAiAdapter({
    api: "chat-completions", apiKey: "fixture", models: [{ id: "gpt-6-luna" }], fetch: send,
  })
  const input = { provider: "openai", model: "gpt-6-luna", messages: [createTextMessage("hello")] }
  const rows = adapter.stream(input, {
    async startProviderAttempt() {
      return { attemptId: "a", attemptNumber: 1, traceparent: "",
        end(outcome) { ends.push(outcome); return {} as never } }
    },
  })
  try {
    for await (const row of rows) throw new Error("unexpected " + row.type)
  } catch (error) {
    const failure = error instanceof Error && Reflect.get(error, "failure")
    if (!failure) throw error
    return { status, message, followed, custom, code: failure.code, cancelled, chain: chain(error),
      ends: JSON.parse(JSON.stringify(ends)) }
  }
  throw Error("the request should have failed")
}

async function sample() {
  const cases = [await collect(302, ""), await collect(200, "", true)]
  for (const text of ["short", "m".repeat(2048), "m".repeat(2049), "é".repeat(1024), "é".repeat(1025),
    ...[19, 20, 25].flatMap(n => [
      "input " + "😀".repeat(n) + " exceeds the context window",
      "input exceeds " + "😀".repeat(n) + " the context window",
    ])]) {
    cases.push(await collect(400, text))
  }
  cases.push(await collect(302, "", false, true), await collect(200, "", true, true))
  return cases
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("retains request IDs on refused redirects and records normalized HTTP failures", async () => {
  const expected = readFileSync(join(dirname(parity), "http_attempt_errors.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
