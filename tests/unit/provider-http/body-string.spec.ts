import { expect, it, vi } from 'vitest'
import { createUserMessage, resolveRetryPolicy, type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { anthropicMessagesProtocol } from '@alvin0/ai-agent-sdk-protocol-anthropic-messages'
import { geminiInteractionsProtocol } from '@alvin0/ai-agent-sdk-protocol-gemini-interactions'
import { openAiChatCompletionsProtocol } from '../../../packages/protocol-openai-chat-completions/src/protocol.ts'
import { openAiResponsesProtocol } from '@alvin0/ai-agent-sdk-protocol-responses'
import { createHttpProvider } from '../../../packages/provider-http/src/configurable/http-provider.ts'
import { createRuntimeHttpProvider } from '../../../packages/provider-http/src/configurable/runtime-provider.ts'
import type { WireProtocol } from '../../../packages/provider-http/src/protocol/protocol.ts'

const serializer = Symbol.for('@alvin0/ai-agent-sdk/provider-http-serialize-body')
const connection = {
  baseUrl: 'https://fixture.invalid',
  headers: {},
  retryPolicy: resolveRetryPolicy(undefined, 'fixture'),
  models: [],
  streamIdleTimeoutMs: 30_000,
}
const model = 'gpt-6-luna'
const options: GenerateOptions = {
  provider: 'offline',
  model,
  maxTokens: 1024,
  temperature: 0.000001,
  tools: [{ name: 'lookup', description: 'Look up a value.', parameters: { type: 'object', default: { a: 0.000001, '2': 1, '1': 1e21 } } }],
  messages: [createUserMessage({ content: [{ type: 'text', text: 'Read é and 🧪.\uD800' }], source: { kind: 'user' } })],
}

async function drain(source: AsyncIterable<StreamChunk>): Promise<void> {
  for await (const _chunk of source) { /* Drain the offline response. */ }
}

function testBytes<Dialect extends object>(protocol: WireProtocol<Dialect>) {
  it(`sends ${protocol.id} bytes directly from the marked serializer`, async () => {
    const body = Object.getOwnPropertyDescriptor(protocol.serialize, serializer)?.value as unknown
    expect(typeof body).toBe('function')
    const encoded = vi.fn(body as (request: Parameters<typeof protocol.serialize>[0], dialect: Dialect) => string)
    const serialize = Object.defineProperty(vi.fn((...args: Parameters<typeof protocol.serialize>) => protocol.serialize(...args)), serializer, { value: encoded })
    const fetch = vi.fn<typeof globalThis.fetch>(async () => Response.json({ error: { message: 'Fixture response' } }, { status: 400 }))
    const adapter = createHttpProvider({
      displayName: 'Fixture',
      protocol: { ...protocol, serialize },
      baseUrl: connection.baseUrl,
      auth: { kind: 'none' },
      models: [{ id: model }],
      fetch,
    })
    const resolved = await adapter.resolveModel('offline', model)
    const expected = JSON.stringify(await protocol.serialize({ options, model: resolved, connection, maxTokens: 1024 }, protocol.defaultDialect))
    const parse = vi.spyOn(JSON, 'parse')
    try {
      await expect(drain(adapter.stream(options))).rejects.toMatchObject({ failure: { status: 400 } })
      expect(parse.mock.calls.some(([input]) => input === expected)).toBe(false)
    } finally {
      parse.mockRestore()
    }
    expect(encoded).toHaveBeenCalledOnce()
    expect(serialize).not.toHaveBeenCalled()
    expect(fetch).toHaveBeenCalledOnce()
    expect(fetch.mock.calls[0]?.[1]?.body).toBe(expected)
  })
}

testBytes(openAiChatCompletionsProtocol)
testBytes(openAiResponsesProtocol)
testBytes(anthropicMessagesProtocol)
testBytes(geminiInteractionsProtocol)

it('uses the public object serializer when a request transform is installed', async () => {
  const serialize = Object.defineProperty(vi.fn((...args: Parameters<typeof openAiChatCompletionsProtocol.serialize>) => openAiChatCompletionsProtocol.serialize(...args)), serializer, { value: vi.fn(() => {
    throw new Error('The body-only path cannot apply request transforms')
  }) })
  const transformRequest = vi.fn((body: unknown) => ({ body, fixture: true }))
  const fetch = vi.fn<typeof globalThis.fetch>(async () => Response.json({ error: { message: 'Fixture response' } }, { status: 400 }))
  const adapter = createHttpProvider({
    displayName: 'Fixture',
    protocol: { ...openAiChatCompletionsProtocol, serialize },
    baseUrl: connection.baseUrl,
    auth: { kind: 'none' },
    models: [{ id: model }],
    fetch,
    transformRequest,
  })
  await expect(drain(adapter.stream(options))).rejects.toMatchObject({ failure: { status: 400 } })
  expect(serialize).toHaveBeenCalledOnce()
  expect(transformRequest).toHaveBeenCalledOnce()
  expect(typeof transformRequest.mock.calls[0]?.[0]).toBe('object')
  expect(JSON.parse(String(fetch.mock.calls[0]?.[1]?.body))).toHaveProperty('fixture', true)
})

it.each([true, false])('enforces runtime JSON limits around a marked serializer with fits=%s', async fits => {
  const protocol = openAiChatCompletionsProtocol
  type Arguments = Parameters<typeof protocol.serialize>
  const raw = Object.getOwnPropertyDescriptor(protocol.serialize, serializer)?.value as (...args: Arguments) => string
  const encode = vi.fn(raw)
  const serialize = Object.defineProperty(vi.fn((...args: Arguments): Readonly<Record<string, unknown>> => {
    throw new Error(`Unexpected public serialization of ${args[0].model.id}`)
  }), serializer, { value: encode })
  const fetch = vi.fn<typeof globalThis.fetch>(async () => Response.json({ error: { message: 'Fixture response' } }, { status: 400 }))
  const adapter = createRuntimeHttpProvider({
    displayName: 'Fixture',
    protocol: { ...protocol, serialize },
    baseUrl: connection.baseUrl,
    auth: { kind: 'none' },
    maxRequestBytes: fits ? 32_768 : 16,
    models: [{ id: model }],
    fetch,
  })
  if (fits) {
    await expect(drain(adapter.stream(options))).rejects.toMatchObject({ failure: { status: 400 } })
    expect(fetch.mock.calls[0]?.[1]?.body).toBe(encode.mock.results[0]?.value)
  } else {
    await expect(drain(adapter.stream(options))).rejects.toMatchObject({ code: 'HTTP_WIRE_BODY_TOO_LARGE' })
    expect(fetch).not.toHaveBeenCalled()
  }
  expect(encode).toHaveBeenCalledOnce()
  expect(serialize).not.toHaveBeenCalled()
})

it('serializes prepared stream demand and closes the reader before a second dispatch', async () => {
  const bodies: unknown[] = []
  const cancellations: number[] = []
  const signals: (AbortSignal | null | undefined)[] = []
  const adapter = createHttpProvider({
    displayName: 'Prepared stream',
    protocol: openAiChatCompletionsProtocol,
    baseUrl: connection.baseUrl,
    auth: { kind: 'none' },
    models: [{ id: model }],
    fetch: async (_url, init) => {
      const index = bodies.length
      bodies.push(init?.body)
      signals.push(init?.signal)
      const body = new ReadableStream<Uint8Array>({
        start(controller) {
          controller.enqueue(new TextEncoder().encode('data: {"choices":[{"index":0,"delta":{"content":"one"}}]}\n\n'))
        },
        cancel() { cancellations.push(index) },
      })
      return new Response(body, { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  const prepared = await adapter.prepareCall('offline', model)
  for (const index of [0, 1]) {
    const stream = prepared.stream(options)[Symbol.asyncIterator]()
    expect(bodies).toHaveLength(index)
    const first = stream.next()
    const closed = stream.return!(undefined)
    const last = stream.next()
    await expect(first).resolves.toMatchObject({ done: false })
    await expect(closed).resolves.toMatchObject({ done: true })
    await expect(last).resolves.toMatchObject({ done: true })
    expect(cancellations).toHaveLength(index + 1)
    expect(signals[index]?.aborted).toBe(true)
  }
  expect(cancellations).toEqual([0, 1])
  expect(typeof bodies[0]).toBe('string')
  expect(bodies[1]).toBe(bodies[0])
})
