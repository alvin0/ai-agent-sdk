import { createServer } from "node:http"
import { expect, it } from "vitest"
import { createTextMessage, withRetry } from "@alvin0/ai-agent-sdk-core"
import { openAiAdapter } from "@alvin0/ai-agent-sdk-provider-openai"
import { sleep } from "./upgrade-fixture"
import { frames } from "./upgrade-stream-pipeline-fixture"

function source(url: string, test: string) {
  const adapter = openAiAdapter({
    apiKey: "fixture", api: "chat-completions", models: [{ id: "gpt-6-luna" }],
    ...test === "idle only" ? {} : { requestTimeoutMs: test === "attempt" ? 500 : 4000 },
    streamIdleTimeoutMs: test.startsWith("idle") ? 500 : 4000,
    async fetch(_, init) {
      const response = await fetch(url, init)
      return new Response(response.body, { headers: response.headers })
    },
  })
  const model = withRetry(adapter, { policy: { mode: "normal", maxRetries: 1,
    backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 } } })
  return model.stream({ provider: "openai", model: "gpt-6-luna", messages: [createTextMessage("hi")] })
}

const cases = ["attempt", "idle", "idle only", "idle complete", "idle finish", "committed"]
it.each(cases)("observes %s during HTTP backpressure", async test => {
  let calls = 0
  let closed = false
  const packet = frames("chat")
  const peer = createServer((request, response) => {
    calls++
    request.resume()
    response.on("close", () => { closed = true })
    response.writeHead(200, { "content-type": "text/event-stream", connection: "close" })
    if (test === "idle complete" || test === "idle finish") {
      response.end(packet.join(""))
      return
    }
    response.write(packet.slice(0, 3).join(""))
    if (test.startsWith("idle")) setTimeout(() => response.end(packet.slice(3).join("")), 50)
    if (test === "committed") setTimeout(() => response.destroy(), 150)
  })
  await new Promise<void>(resolve => peer.listen(0, "127.0.0.1", resolve))
  const address = peer.address()
  if (!address || typeof address === "string") throw new Error("missing address")
  const reader = source(`http://127.0.0.1:${address.port}`, test)[Symbol.asyncIterator]()
  try {
    expect((await reader.next()).value).toMatchObject({ type: "block-start" })
    if (test === "idle finish") {
      for (const type of ["text-delta", "text-delta", "text-delta", "block-end", "usage", "finish"]) {
        expect((await reader.next()).value).toMatchObject({ type })
      }
    }
    await sleep(1000)
    expect(closed).toBe(true)
    if (test === "committed") {
      for (const text of ["A", "é", "🦋"]) {
        expect((await reader.next()).value).toMatchObject({ type: "text-delta", text })
      }
      await expect(reader.next()).rejects.toMatchObject({ code: "STREAM_CLOSED" })
    } else {
      const message = test.startsWith("idle") ? "OpenAI stream idle for more than 500ms" :
        "OpenAI request exceeded its 500ms time limit"
      await expect(reader.next()).rejects.toMatchObject({ code: "TIMEOUT", message })
    }
    expect(calls).toBe(1)
  } finally {
    await reader.return?.()
    peer.closeAllConnections()
    peer.close()
  }
})

it.each(["block-start", "usage"])("keeps the attempt callback boundary on timeout after %s", async pause => {
  const peer = createServer((request, response) => {
    request.resume()
    response.writeHead(200, { "content-type": "text/event-stream", connection: "close" })
    response.end(frames("responses").join(""))
  })
  await new Promise<void>(resolve => peer.listen(0, "127.0.0.1", resolve))
  const address = peer.address()
  if (!address || typeof address === "string") throw new Error("missing address")
  const adapter = openAiAdapter({
    apiKey: "fixture", api: "responses", models: [{ id: "gpt-6-luna" }], requestTimeoutMs: 500,
    async fetch(_, init) {
      const response = await fetch(`http://127.0.0.1:${address.port}`, init)
      return new Response(response.body, { headers: response.headers })
    },
  })
  const input = { provider: "openai", model: "gpt-6-luna", messages: [createTextMessage("hi")] }
  const bills: unknown[] = []
  const reader = adapter.stream(input, {
    async startProviderAttempt() {
      return { attemptId: "p", attemptNumber: 1, traceparent: "",
        end(outcome) {
          bills.push(outcome.reported)
          return {} as never
        },
      }
    },
  })[Symbol.asyncIterator]()
  try {
    for (;;) {
      const row = await reader.next()
      if (row.done) throw new Error("stream ended early")
      if (row.value.type === pause) break
    }
    await sleep(900)
    await expect(reader.next()).rejects.toMatchObject({ code: "TIMEOUT" })
    expect(bills).toEqual(pause === "usage" ? [{ inputTokens: 3, outputTokens: 2, totalTokens: 5 }] : [undefined])
  } finally {
    await reader.return?.()
    peer.closeAllConnections()
    peer.close()
  }
})
