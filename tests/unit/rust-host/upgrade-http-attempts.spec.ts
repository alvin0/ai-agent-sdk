import { readFileSync } from "node:fs"
import { createServer } from "node:http"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ModelRegistry, withRetry } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { anthropicAdapter } from "@alvin0/ai-agent-sdk-provider-anthropic"

interface Case {
  name: string
  tape: string[]
  progress: object[]
  reported: object
  authoritative: boolean
  attempts: object[]
  details: object[]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const rows = JSON.parse(readFileSync(join(dirname(parity), "http_attempts.json"), "utf8")) as Case[]

function start(url: string, name: string) {
  const registry = new ModelRegistry()
  const adapter = anthropicAdapter({
    apiKey: "fixture", models: [{ id: "test" }],
    ...name === "timeout" ? { requestTimeoutMs: 500 } : {},
    async fetch(_, init) {
      const response = await fetch(url, init)
      return new Response(response.body, { headers: response.headers })
    },
  })
  registry.registerAdapter(["test"], name !== "retried" ? adapter : withRetry(adapter, { policy: {
    mode: "normal", maxRetries: 1, backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 },
  } }))
  return defineAgent({ id: "progress", provider: "test", model: "test", effort: "low",
    instructions: "Reply.", compaction: false }).createSession({ registry })
}

it.each(rows)("accounts for a $name HTTP stream by physical attempt", async row => {
  let calls = 0
  const peer = createServer((request, response) => {
    request.resume()
    response.writeHead(200, { "content-type": "text/event-stream", connection: "close", "x-request-id": "sample" })
    response.write(row.tape[calls++] ?? "")
    if (row.name !== "timeout") response.end()
  })
  await new Promise<void>(resolve => peer.listen(0, "127.0.0.1", resolve))
  const address = peer.address()
  if (!address || typeof address === "string") throw new Error("missing address")
  const session = start(`http://127.0.0.1:${address.port}`, row.name)
  try {
    const handle = session.stream("hello")
    const progress = []
    for await (const event of handle) if (event.type === "usage-progress") progress.push(event.usage)
    const report = await handle.report
    expect(calls).toBe(row.tape.length)
    expect(progress).toEqual(row.progress)
    expect(report.usage.reported).toEqual(row.reported)
    expect(report.usage.authoritative).toBe(row.authoritative)
    const attempts = report.modelCalls.flatMap(call => call.attempts.map(({ coverage, reported }) =>
      ({ coverage, reported })))
    expect(attempts).toEqual(row.attempts)
    const details = report.modelCalls.flatMap(call => call.attempts.map(attempt => ({
      id: !!attempt.attemptId, span: !!attempt.spanId, number: attempt.attemptNumber,
      status: attempt.status, start: !!attempt.startedAt, end: !!attempt.endedAt,
      duration: attempt.durationMs >= 0, first: attempt.firstOutputMs !== undefined,
      dispatch: attempt.dispatchState, origin: attempt.origin === 'https://api.anthropic.com',
      statusCode: attempt.httpStatus, request: attempt.providerRequestId, error: attempt.error,
      estimated: attempt.estimated,
    })))
    expect(details).toEqual(row.details)
  } finally {
    await session.close()
    peer.closeAllConnections()
    peer.close()
  }
})
