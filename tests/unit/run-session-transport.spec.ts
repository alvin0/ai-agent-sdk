import { expect, it, vi } from 'vitest'
import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import { ModelRegistry, createTextMessage, withRetry } from '@alvin0/ai-agent-sdk-core'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { createHttpProvider } from '@alvin0/ai-agent-sdk-provider-http'
import { openAiChatCompletionsProtocol } from '../../packages/protocol-openai-chat-completions/src/index.ts'

it('retains transport accounting in session model steps', async () => {
  const reply = [
    'data: {"choices":[{"index":0,"delta":{"content":"Checked."}}]}',
    'data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}',
    'data: {"choices":[],"usage":{"prompt_tokens":99,"completion_tokens":3,"total_tokens":102}}',
    'data: [DONE]', '',
  ].join('\n\n')
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], createHttpProvider({
    displayName: 'Offline', baseUrl: 'https://fixture.invalid', protocol: openAiChatCompletionsProtocol,
    models: [{ id: 'gpt-6-luna' }], auth: { kind: 'none' },
    fetch: async () => new Response(reply, { headers: { 'content-type': 'text/event-stream' } }),
  }))
  const session = defineAgent({
    id: 'request-session', mode: 'basic', provider: 'offline', model: 'gpt-6-luna',
    instructions: 'Check the supplied evidence.', compaction: false, memory: { autoCaptureObjective: false },
  }).createSession({ registry })
  const runtime = requireRustRuntime() as unknown as { transportAttempt(input: string): string }
  const spy = vi.spyOn(runtime, 'transportAttempt')
  try {
    const result = await session.run('hello')
    const reported = { inputTokens: 99, outputTokens: 3, totalTokens: 102 }
    expect(result.report.modelCalls).toMatchObject([{
      provider: 'offline', model: 'gpt-6-luna', status: 'success', finishReason: 'stop', dispatchState: 'sent',
      coverage: 'complete', reported, firstOutputMs: expect.any(Number), authoritative: true,
      attempts: [{ attemptNumber: 1, status: 'success', dispatchState: 'sent', origin: 'https://fixture.invalid',
        httpStatus: 200, firstOutputMs: expect.any(Number), coverage: 'complete', reported }],
    }])
    expect(spy).toHaveBeenCalledTimes(1)
    expect(result.text).toBe('Checked.')
  } finally { spy.mockRestore(); await session.close() }
})

for (const scenario of ['missing', 'retry', 'rejection', 'transient'] as const) {
  it(`matches registry accounting for ${scenario}`, async () => {
    async function run(control: boolean) {
      const registry = new ModelRegistry(control ? { defaults: {} } : {})
      let calls = 0
      const bodies: unknown[] = []
      const adapter = createHttpProvider({
        displayName: 'Offline', baseUrl: 'https://fixture.invalid', protocol: openAiChatCompletionsProtocol,
        models: [{ id: 'gpt-6-luna' }], auth: { kind: 'none' },
        retryPolicy: { mode: 'normal', maxRetries: 1, backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 } },
        fetch: async (_, init) => {
          bodies.push(init?.body)
          calls++
          if (scenario === 'rejection') return new Response('{}', { status: 403 })
          if (scenario === 'transient' || (scenario === 'retry' && calls === 1)) return new Response('{}', { status: 503 })
          return new Response([
            'data: {"choices":[{"index":0,"delta":{"content":"ok"}}]}',
            'data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}',
            ...(scenario === 'missing' ? [] : ['data: {"choices":[],"usage":{"prompt_tokens":4,"completion_tokens":2,"total_tokens":6}}']),
            'data: [DONE]', '',
          ].join('\n\n'), { headers: { 'content-type': 'text/event-stream' } })
        },
      })
      registry.registerAdapter(['offline'], scenario === 'retry' ? withRetry(adapter) : adapter)
      const session = defineAgent({ id: 'attempts', mode: 'basic', provider: 'offline', model: 'gpt-6-luna',
        instructions: 'Test.', compaction: false, memory: { autoCaptureObjective: false } }).createSession({ registry })
      try {
        const result = await session.run('hello 🌍')
        if (scenario === 'retry') {
          expect(bodies[0]).toContain('hello 🌍')
          expect(bodies).toEqual([bodies[0], bodies[0]])
        }
        return { calls, report: result.report }
      } catch (error) {
        if (error instanceof Error && 'report' in error) return { calls, report: error.report }
        throw error
      } finally { await session.close() }
    }
    const omit = /^(runId|traceId|modelCallId|spanId|attemptId|startedAt|endedAt|durationMs|firstOutputMs)$/
    const normalize = (value: unknown) => JSON.parse(JSON.stringify(value, (key, item: unknown) =>
      omit.test(key) ? typeof item : item)) as unknown
    const control = await run(true)
    expect(control.calls).toBe(scenario === 'retry' ? 2 : 1)
    expect(normalize(await run(false))).toEqual(normalize(control))
  })
}

it('admits a retained chat body by UTF-8 bytes before fetch', async () => {
  const bodies: string[] = []
  async function attempt(maxRequestBytes: number) {
    const registry = new ModelRegistry()
    registry.registerAdapter(['offline'], createHttpProvider({
      displayName: 'Offline', baseUrl: 'https://fixture.invalid', protocol: openAiChatCompletionsProtocol,
      auth: { kind: 'none' }, maxRequestBytes,
      fetch: async (_, init) => {
        bodies.push(String(init?.body))
        return new Response('data: [DONE]\n\n', { headers: { 'content-type': 'text/event-stream' } })
      },
    }))
    const stream = registry.stream({
      provider: 'offline', model: 'gpt-6-luna',
      messages: [createTextMessage('🌍')],
    })
    const chunks = []
    for await (const chunk of stream) chunks.push(chunk)
    return chunks
  }
  await attempt(4096)
  const body = bodies[0]!
  expect(body).toContain('🌍')
  const length = new TextEncoder().encode(body).length
  expect(length).toBeGreaterThan(body.length)
  expect((await attempt(length - 1)).at(-1)).toMatchObject({
    type: 'finish', reason: { kind: 'error', failure: { code: 'INVALID_REQUEST' } },
  })
  await attempt(length)
  expect(bodies).toEqual([body, body])
})
